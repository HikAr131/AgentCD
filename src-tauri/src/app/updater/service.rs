//! The update state machine: check, download, verify and stage. One step runs at a time.
#[cfg(windows)]
use super::{files, network, transaction};
use super::{
    manifest::{self, Channel, Manifest, Version, MANIFEST_LIMIT},
    NetError, UpdateError, UpdateState, UpdateStatus,
};
use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

struct State {
    status: UpdateStatus,
    manifest: Option<Manifest>,
    busy: bool,
    auto_checked: bool,
    cancel_download: bool,
}

pub struct UpdateService {
    #[cfg_attr(not(windows), allow(dead_code))]
    root: PathBuf,
    current: Version,
    channel: Channel,
    inner: Mutex<State>,
}

/// The payload's notes, one entry per non-empty line.
fn split_notes(notes: &str) -> Vec<String> {
    notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg_attr(not(windows), allow(dead_code))]
const PACKAGE_FILE: &str = "update-package.exe";

impl UpdateService {
    /// `root` is the data folder; downloads go to `<root>\updates`.
    pub fn new(root: PathBuf, current_version: &str) -> Result<Self, UpdateError> {
        Ok(Self::with_channel(
            root,
            Version::parse(current_version)?,
            Channel::from_process()?,
        ))
    }

    fn with_channel(root: PathBuf, current: Version, channel: Channel) -> Self {
        Self {
            root,
            current,
            channel,
            inner: Mutex::new(State {
                status: UpdateStatus::initial(&current.to_string()),
                manifest: None,
                busy: false,
                auto_checked: false,
                cancel_download: false,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> UpdateStatus {
        self.lock().status.clone()
    }

    fn blank(&self, state: UpdateState) -> UpdateStatus {
        UpdateStatus {
            state,
            ..UpdateStatus::initial(&self.current.to_string())
        }
    }

    /// The automatic check runs once per launch and does nothing after any earlier check.
    pub fn check(
        &self,
        manual: bool,
        emit: impl Fn(UpdateStatus),
    ) -> Result<UpdateStatus, UpdateError> {
        {
            let mut state = self.lock();
            if state.busy {
                return Err(UpdateError::Busy);
            }
            if !manual && state.auto_checked {
                return Ok(state.status.clone());
            }
            state.auto_checked = true;
            state.busy = true;
            state.status.state = UpdateState::Checking;
            state.status.error = None;
            state.status.cancelled = false;
        }
        emit(self.snapshot());
        let checked = self.fetch_verified();
        let status = {
            let mut state = self.lock();
            state.busy = false;
            match checked {
                Ok(Some(manifest)) => {
                    // `verify` has parsed it already; this only normalises `v1.2` to `1.2.0`.
                    let version = Version::parse(&manifest.version)
                        .map(|version| version.to_string())
                        .unwrap_or_else(|_| manifest.version.clone());
                    crate::log_info!("update: v{version} is available");
                    state.status = UpdateStatus {
                        version: Some(version),
                        notes: split_notes(&manifest.notes),
                        ..self.blank(UpdateState::Available)
                    };
                    state.manifest = Some(manifest);
                }
                Ok(None) => {
                    state.status = self.blank(UpdateState::UpToDate);
                    state.manifest = None;
                }
                Err(error) => {
                    crate::log_warn!(
                        "update check failed ({}, {})",
                        error.code(),
                        if manual { "manual" } else { "automatic" }
                    );
                    state.status = if manual {
                        UpdateStatus {
                            error: Some(error),
                            ..self.blank(UpdateState::Error)
                        }
                    } else {
                        self.blank(UpdateState::Idle)
                    };
                    state.manifest = None;
                }
            }
            state.status.clone()
        };
        emit(status.clone());
        Ok(status)
    }

    fn fetch_verified(&self) -> Result<Option<Manifest>, UpdateError> {
        let mut checked = Err(UpdateError::Network);
        for url in &self.channel.manifests {
            checked = fetch_manifest(&self.channel, url)
                .and_then(|bytes| manifest::verify(&bytes, &self.channel, self.current));
            if checked.is_ok() {
                break;
            }
        }
        checked
    }

    /// `true` when a running download will stop; the state then returns to `available`.
    pub fn cancel_download(&self) -> bool {
        let mut state = self.lock();
        if !state.busy || state.status.state != UpdateState::Downloading {
            return false;
        }
        state.cancel_download = true;
        true
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn download_cancelled(&self) -> bool {
        self.lock().cancel_download
    }

    /// The version an install would fetch: a verified manifest is held and nothing else runs.
    pub fn installable_version(&self) -> Result<String, UpdateError> {
        let state = self.lock();
        if state.busy {
            return Err(UpdateError::Busy);
        }
        match (&state.manifest, &state.status.version, state.status.state) {
            (Some(manifest), Some(version), UpdateState::Available | UpdateState::Error)
                if Version::parse(&manifest.version).is_ok_and(|held| held > self.current) =>
            {
                Ok(version.clone())
            }
            _ => Err(UpdateError::Manifest),
        }
    }

    /// After a staged update could not be handed over: back to `available`, or to `error`.
    pub fn finish_install(&self, error: Option<UpdateError>) {
        let mut state = self.lock();
        state.busy = false;
        state.status.state = if error.is_some() {
            UpdateState::Error
        } else {
            UpdateState::Available
        };
        state.status.error = error;
    }

    #[cfg(windows)]
    pub fn prepare_install_with_status(
        &self,
        version: &str,
        emit: impl Fn(UpdateStatus),
    ) -> Result<Option<transaction::PreparedUpdate>, UpdateError> {
        self.prepare_using(
            version,
            emit,
            |manifest| self.download(manifest),
            |download, manifest| {
                let original = transaction::current_image_path()?;
                transaction::PreparedUpdate::prepare(original, download, manifest)
            },
        )
    }

    /// For the host fixture in `tools/`: the real install path without a window.
    #[cfg(all(windows, debug_assertions))]
    pub fn prepare_install_fixture(
        &self,
        version: &str,
    ) -> Result<transaction::PreparedUpdate, UpdateError> {
        self.prepare_install_with_status(version, |_| {})?
            .ok_or(UpdateError::Download)
    }

    /// `Ok(None)`: the user cancelled the download. Every step after the start is reflected in
    /// the status; a refusal before it (busy, no verified manifest) leaves the status alone.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn prepare_using<T>(
        &self,
        version: &str,
        emit: impl Fn(UpdateStatus),
        download: impl FnOnce(&Manifest) -> Result<PathBuf, UpdateError>,
        prepare: impl FnOnce(PathBuf, &Manifest) -> Result<T, UpdateError>,
    ) -> Result<Option<T>, UpdateError> {
        let manifest = {
            let mut state = self.lock();
            if state.busy {
                return Err(UpdateError::Busy);
            }
            let manifest = state
                .manifest
                .clone()
                .filter(|m| Version::parse(&m.version).ok() == Version::parse(version).ok())
                .ok_or(UpdateError::Manifest)?;
            if Version::parse(&manifest.version)? <= self.current {
                return Err(UpdateError::Manifest);
            }
            state.busy = true;
            state.cancel_download = false;
            state.status.state = UpdateState::Downloading;
            state.status.error = None;
            state.status.cancelled = false;
            manifest
        };
        emit(self.snapshot());
        let downloaded = download(&manifest);
        let path = {
            // This lock decides whether cancellation or installation wins.
            let mut state = self.lock();
            if state.cancel_download {
                let cleanup = self.remove_package();
                state.busy = false;
                state.cancel_download = false;
                match cleanup {
                    Ok(()) => {
                        state.status.state = UpdateState::Available;
                        state.status.cancelled = true;
                    }
                    Err(error) => {
                        state.status.state = UpdateState::Error;
                        state.status.error = Some(error);
                    }
                }
                let status = state.status.clone();
                drop(state);
                crate::log_info!("update: download cancelled");
                emit(status);
                return cleanup.map(|_| None);
            }
            match downloaded {
                Ok(path) => {
                    state.status.state = UpdateState::Installing;
                    path
                }
                Err(error) => {
                    state.busy = false;
                    state.status.state = UpdateState::Error;
                    state.status.error = Some(error);
                    let status = state.status.clone();
                    drop(state);
                    crate::log_warn!("update download failed ({})", error.code());
                    emit(status);
                    return Err(error);
                }
            }
        };
        emit(self.snapshot());
        let result = prepare(path, &manifest);
        let mut state = self.lock();
        if let Err(error) = &result {
            state.busy = false;
            state.status.state = UpdateState::Error;
            state.status.error = Some(*error);
            crate::log_warn!("update could not be staged ({})", error.code());
        }
        let status = state.status.clone();
        drop(state);
        emit(status);
        result.map(Some)
    }

    #[cfg(windows)]
    fn remove_package(&self) -> Result<(), UpdateError> {
        files::remove(&self.root.join("updates").join(PACKAGE_FILE))
    }

    #[cfg(not(windows))]
    fn remove_package(&self) -> Result<(), UpdateError> {
        Ok(())
    }

    #[cfg(windows)]
    fn download(&self, manifest: &Manifest) -> Result<PathBuf, UpdateError> {
        use std::io::Write;
        let updates = files::updates(&self.root)?;
        let path = updates.join(PACKAGE_FILE);
        let mut result = Err(UpdateError::Download);
        for url in &manifest.package.urls {
            files::remove(&path)?;
            if self.download_cancelled() {
                return Err(UpdateError::Download);
            }
            result = (|| {
                let mut destination = files::create(&path)?;
                let count = network::transfer_cancellable(
                    &self.channel,
                    url,
                    manifest.package.size,
                    true,
                    &mut destination,
                    || self.download_cancelled(),
                )
                .map_err(|error| match error {
                    NetError::TooLarge => UpdateError::Verify,
                    NetError::Write => UpdateError::Replace,
                    NetError::Failed | NetError::Untrusted | NetError::Cancelled => {
                        UpdateError::Download
                    }
                })?;
                destination
                    .flush()
                    .and_then(|_| destination.sync_all())
                    .map_err(|_| files::failure())?;
                drop(destination);
                if count != manifest.package.size {
                    return Err(UpdateError::Verify);
                }
                files::verify(&path, manifest.package.size, &manifest.package.sha256)
            })();
            if result.is_ok() {
                return Ok(path);
            }
        }
        let _ = files::remove(&path);
        result.map(|_| path)
    }
}

fn fetch_manifest(channel: &Channel, url: &str) -> Result<Vec<u8>, UpdateError> {
    #[cfg(windows)]
    let bytes = network::get(channel, url, MANIFEST_LIMIT as u64, false);
    #[cfg(not(windows))]
    let bytes = super::curl::get(channel, url, MANIFEST_LIMIT as u64);
    bytes.map_err(|error| match error {
        NetError::TooLarge => UpdateError::Manifest,
        _ => UpdateError::Network,
    })
}

#[cfg(test)]
mod tests {
    use super::manifest::tests::{channel_for, envelope, payload, signing_key};
    use super::manifest::{verify, Package, RELEASE_PAGE};
    use super::*;
    use std::{
        collections::BTreeMap,
        fs,
        sync::{Arc, Barrier},
    };

    fn available_service(root: PathBuf) -> UpdateService {
        let manifest = Manifest {
            format: 1,
            version: "0.0.2".into(),
            notes: "Fixture".into(),
            package: Package {
                urls: vec![],
                size: 3,
                sha256: "0".repeat(64),
            },
            release_page: RELEASE_PAGE.into(),
        };
        let service =
            UpdateService::with_channel(root, Version([0, 0, 1]), Channel::production().unwrap());
        {
            let mut state = service.lock();
            state.status.state = UpdateState::Available;
            state.status.version = Some(manifest.version.clone());
            state.status.notes = vec![manifest.notes.clone()];
            state.manifest = Some(manifest);
            state.auto_checked = true;
        }
        service
    }

    #[test]
    fn notes_are_split_into_non_empty_lines() {
        assert_eq!(
            split_notes("  First\r\n\n\t\nSecond line  \n"),
            ["First", "Second line"]
        );
        assert!(split_notes("").is_empty());
    }

    #[test]
    fn cancellation_wins_before_prepare_and_retains_a_retryable_verified_manifest() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let root = tempfile::tempdir().unwrap();
        let service = Arc::new(available_service(root.path().into()));
        let path = root.path().join("updates").join(PACKAGE_FILE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let prepared = Arc::new(AtomicBool::new(false));
        let worker = {
            let service = service.clone();
            let entered = entered.clone();
            let release = release.clone();
            let prepared = prepared.clone();
            let path = path.clone();
            std::thread::spawn(move || {
                service.prepare_using(
                    "0.0.2",
                    |_| {},
                    |_| {
                        fs::write(&path, b"partial").unwrap();
                        entered.wait();
                        release.wait();
                        Ok(path)
                    },
                    |_, _| {
                        prepared.store(true, Ordering::SeqCst);
                        Ok(())
                    },
                )
            })
        };
        entered.wait();
        assert_eq!(service.snapshot().state, UpdateState::Downloading);
        assert_eq!(service.installable_version(), Err(UpdateError::Busy));
        assert!(service.cancel_download());
        release.wait();
        assert!(worker.join().unwrap().unwrap().is_none());
        assert!(!prepared.load(Ordering::SeqCst));
        #[cfg(windows)]
        assert!(!path.exists());
        let status = service.snapshot();
        assert_eq!(status.state, UpdateState::Available);
        assert_eq!(status.version.as_deref(), Some("0.0.2"));
        assert!(status.cancelled);
        assert_eq!(status.error, None);
        assert!(service.lock().manifest.is_some());
        assert!(!service.cancel_download());
        assert_eq!(service.installable_version().unwrap(), "0.0.2");
        assert!(service
            .prepare_using("0.0.2", |_| {}, |_| Ok(path.clone()), |_, _| Ok(()))
            .unwrap()
            .is_some());
        assert!(!service.snapshot().cancelled);
    }

    #[test]
    fn installation_transition_rejects_a_late_cancellation() {
        let root = tempfile::tempdir().unwrap();
        let service = Arc::new(available_service(root.path().into()));
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let worker = {
            let service = service.clone();
            let entered = entered.clone();
            let release = release.clone();
            std::thread::spawn(move || {
                service.prepare_using(
                    "0.0.2",
                    |_| {},
                    |_| Ok(PathBuf::new()),
                    |_, _| {
                        entered.wait();
                        release.wait();
                        Ok(())
                    },
                )
            })
        };
        entered.wait();
        assert_eq!(service.snapshot().state, UpdateState::Installing);
        assert!(!service.cancel_download());
        release.wait();
        assert!(worker.join().unwrap().unwrap().is_some());
    }

    #[test]
    fn failed_download_or_staging_keeps_the_version_and_reports_the_code() {
        let root = tempfile::tempdir().unwrap();
        let service = available_service(root.path().into());
        let seen = Mutex::new(Vec::new());
        assert_eq!(
            service
                .prepare_using(
                    "0.0.2",
                    |status| seen.lock().unwrap().push(status.state),
                    |_| Err(UpdateError::Download),
                    |_, _| Ok(()),
                )
                .unwrap_err(),
            UpdateError::Download
        );
        assert_eq!(
            *seen.lock().unwrap(),
            [UpdateState::Downloading, UpdateState::Error]
        );
        let status = service.snapshot();
        assert_eq!(status.error, Some(UpdateError::Download));
        assert_eq!(status.version.as_deref(), Some("0.0.2"));
        // A verified manifest is still held, so the install can be retried from the error.
        assert_eq!(service.installable_version().unwrap(), "0.0.2");
        assert_eq!(
            service
                .prepare_using(
                    "0.0.2",
                    |_| {},
                    |_| Ok(PathBuf::new()),
                    |_, _| Err::<(), _>(UpdateError::Replace),
                )
                .unwrap_err(),
            UpdateError::Replace
        );
        assert_eq!(service.snapshot().error, Some(UpdateError::Replace));
        service.finish_install(None);
        assert_eq!(service.snapshot().state, UpdateState::Available);
        assert_eq!(service.snapshot().error, None);
    }

    #[test]
    fn install_requires_the_verified_newer_version() {
        let root = tempfile::tempdir().unwrap();
        let service = available_service(root.path().into());
        for wrong in ["0.0.3", "0.0.1", "x"] {
            assert_eq!(
                service
                    .prepare_using(wrong, |_| {}, |_| Ok(PathBuf::new()), |_, _| Ok(()))
                    .unwrap_err(),
                UpdateError::Manifest
            );
        }
        assert_eq!(service.snapshot().state, UpdateState::Available);
        let idle = UpdateService::with_channel(
            root.path().into(),
            Version([0, 0, 1]),
            Channel::production().unwrap(),
        );
        assert_eq!(idle.installable_version(), Err(UpdateError::Manifest));
    }

    /// Serves `body` with HTTP status `code` to every request on a loopback port.
    #[cfg(windows)]
    fn serve(code: u16, body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/update.json", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {code} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        (url, handle)
    }

    #[cfg(windows)]
    fn loopback_service(url: String) -> UpdateService {
        let key = signing_key();
        let mut channel = channel_for(&key);
        channel.manifests = vec![url];
        channel.test = true;
        let dir = std::env::temp_dir();
        UpdateService::with_channel(dir, Version([0, 0, 1]), channel)
    }

    #[cfg(windows)]
    #[test]
    fn manual_check_finds_a_signed_newer_version_and_reports_failures() {
        let key = signing_key();
        let mut manifest: serde_json::Value = serde_json::from_slice(&payload("0.0.2")).unwrap();
        manifest["package"]["urls"] = serde_json::json!(["http://127.0.0.1:9/AgentCD.exe"]);
        let body = envelope(&key, "k1", &serde_json::to_vec(&manifest).unwrap());
        let (url, server) = serve(200, body);
        let service = loopback_service(url);
        let seen = Mutex::new(Vec::new());
        let status = service
            .check(true, |status| seen.lock().unwrap().push(status.state))
            .unwrap();
        server.join().unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            [UpdateState::Checking, UpdateState::Available]
        );
        assert_eq!(status.version.as_deref(), Some("0.0.2"));
        assert_eq!(status.notes, ["First line", "Second line"]);
        assert_eq!(status.error, None);

        let (url, server) = serve(404, Vec::new());
        let service = loopback_service(url);
        let status = service.check(true, |_| {}).unwrap();
        server.join().unwrap();
        assert_eq!(status.state, UpdateState::Error);
        assert_eq!(status.error, Some(UpdateError::Network));
        assert_eq!(status.version, None);

        let (url, server) = serve(200, b"{\"kid\":\"k1\"}".to_vec());
        let service = loopback_service(url);
        assert_eq!(
            service.check(true, |_| {}).unwrap().error,
            Some(UpdateError::Manifest)
        );
        server.join().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn automatic_check_fails_silently_and_runs_once() {
        let (url, server) = serve(500, Vec::new());
        let service = loopback_service(url);
        let status = service.check(false, |_| {}).unwrap();
        server.join().unwrap();
        assert_eq!(status.state, UpdateState::Idle);
        assert_eq!(status.error, None);
        // A second automatic check is a no-op that never reaches the network.
        assert_eq!(service.check(false, |_| {}).unwrap(), status);
    }

    #[cfg(windows)]
    #[test]
    fn pre_cancelled_transfer_never_opens_the_network_or_writes_bytes() {
        let mut bytes = Vec::new();
        let error = network::transfer_cancellable(
            &Channel::production().unwrap(),
            "https://untrusted.invalid/",
            3,
            true,
            &mut bytes,
            || true,
        )
        .unwrap_err();
        assert_eq!(error, NetError::Cancelled);
        assert!(bytes.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn untrusted_package_url_is_refused_before_connecting() {
        let mut bytes = Vec::new();
        assert_eq!(
            network::transfer_cancellable(
                &Channel::production().unwrap(),
                "https://example.com/AgentCD.exe",
                3,
                true,
                &mut bytes,
                || false,
            )
            .unwrap_err(),
            NetError::Untrusted
        );
    }

    fn fixture() -> (PathBuf, Channel) {
        let root = PathBuf::from(
            std::env::var("AGENTCD_UPDATE_FIXTURES").expect("Run node tools/test-update.mjs"),
        );
        let keys: BTreeMap<String, String> =
            serde_json::from_slice(&fs::read(root.join("test-key-public.json")).unwrap()).unwrap();
        let url = fs::read_to_string(root.join("manifest-url.txt")).unwrap();
        (
            root,
            Channel {
                manifests: vec![url.trim().to_string()],
                keys,
                test: true,
            },
        )
    }

    #[test]
    #[ignore = "Run node tools/test-update.mjs for the loopback fixture service"]
    fn node_signed_original_bytes_verify_and_tampering_never_becomes_available() {
        use base64::Engine;
        let (root, channel) = fixture();
        let bytes = fs::read(root.join("node-manifest.json")).unwrap();
        assert_eq!(
            verify(&bytes, &channel, Version::parse("0.0.1").unwrap())
                .unwrap()
                .unwrap()
                .version,
            "0.0.2"
        );
        let mut envelope: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let mut payload = base64::engine::general_purpose::STANDARD
            .decode(envelope["payload"].as_str().unwrap())
            .unwrap();
        payload[0] = b'!';
        envelope["payload"] = base64::engine::general_purpose::STANDARD
            .encode(payload)
            .into();
        let error = verify(
            &serde_json::to_vec(&envelope).unwrap(),
            &channel,
            Version::parse("0.0.1").unwrap(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            UpdateError::Signature,
            "Signature must be checked before malformed JSON is parsed"
        );
        assert!(verify(
            &fs::read(root.join("node-old-manifest.json")).unwrap(),
            &channel,
            Version::parse("0.0.1").unwrap()
        )
        .unwrap()
        .is_none());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Run node tools/test-update.mjs for the loopback fixture service"]
    fn loopback_001_to_002_download_and_ready_handoff() {
        use super::transaction::{tests::handoff_turn, HandoffOutcome, PreparedUpdate};
        let _turn = handoff_turn();
        let (fixtures, channel) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let service = UpdateService::with_channel(
            dir.path().into(),
            Version::parse("0.0.1").unwrap(),
            channel,
        );
        let status = service.check(true, |_| {}).unwrap();
        assert_eq!(status.state, UpdateState::Available);
        assert_eq!(status.version.as_deref(), Some("0.0.2"));
        let manifest = service.lock().manifest.clone().unwrap();
        let download = service.download(&manifest).unwrap();
        let original = dir.path().join("AgentCD.exe");
        fs::copy(fixtures.join("crash.exe"), &original).unwrap();
        let prepared = PreparedUpdate::prepare(original.clone(), download, &manifest).unwrap();
        assert_eq!(prepared.handoff(|| Ok(())).unwrap(), HandoffOutcome::Ready);
        assert_eq!(
            fs::read(&original).unwrap(),
            fs::read(fixtures.join("ready.exe")).unwrap()
        );
        std::thread::sleep(std::time::Duration::from_millis(1700));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Run node tools/test-update.mjs for the loopback fixture service"]
    fn network_rejects_redirect_outside_loopback_and_declared_oversize() {
        let (_, channel) = fixture();
        let base = channel.manifests[0].trim_end_matches("/update.json");
        assert_eq!(
            network::get(&channel, &format!("{base}/redirect-evil"), 10, true).unwrap_err(),
            NetError::Untrusted
        );
        assert_eq!(
            network::get(&channel, &format!("{base}/oversize"), 10, true).unwrap_err(),
            NetError::TooLarge
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Run node tools/test-update.mjs for the loopback fixture service"]
    fn network_cancellation_stops_after_the_first_partial_package_write() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct CancelAfterWrite {
            bytes: Vec<u8>,
            cancelled: Arc<AtomicBool>,
        }
        impl std::io::Write for CancelAfterWrite {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.bytes.extend_from_slice(bytes);
                self.cancelled.store(true, Ordering::SeqCst);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let (root, channel) = fixture();
        let manifest = verify(
            &fs::read(root.join("node-manifest.json")).unwrap(),
            &channel,
            Version([0, 0, 1]),
        )
        .unwrap()
        .unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut writer = CancelAfterWrite {
            bytes: Vec::new(),
            cancelled: cancelled.clone(),
        };
        let error = network::transfer_cancellable(
            &channel,
            &manifest.package.urls[0],
            manifest.package.size,
            true,
            &mut writer,
            || cancelled.load(Ordering::SeqCst),
        )
        .unwrap_err();
        assert_eq!(error, NetError::Cancelled);
        assert!(!writer.bytes.is_empty());
        assert!((writer.bytes.len() as u64) < manifest.package.size);
    }

    #[test]
    #[ignore = "Run node tools/release.mjs for a locally prepared production release"]
    fn locally_prepared_production_manifest_uses_client_verifier() {
        let path = std::env::var("AGENTCD_RELEASE_MANIFEST").expect("Run node tools/release.mjs");
        let bytes = fs::read(path).unwrap();
        assert!(
            verify(&bytes, &Channel::production().unwrap(), Version([0, 0, 0]))
                .unwrap()
                .is_some()
        );
    }
}
