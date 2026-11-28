//! Windows: swapping the running exe for the verified download and handing over to the new one.
//!
//! `<stem>.new.exe` is staged next to the running `<stem>.exe`, the running file is renamed to
//! `<stem>.old.exe` and the staged one takes the original name. The old process then starts the
//! new one with `--after-update <old pid>` and waits up to 30 s for the named event
//! `Local\AgentCD.UpdateReady.<old pid>`. Without it the new process is ended, the files are put
//! back and the old version starts again with `--update-failed`.
use super::{files, manifest::Manifest, UpdateError};
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    process::CommandExt,
};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};

pub const AFTER_UPDATE: &str = "--after-update";
pub const UPDATE_FAILED: &str = "--update-failed";
/// Marks the copy started after a self-heal rename, so it never restarts itself again.
pub const HEALED: &str = "--healed";
/// The mutex of tauri-plugin-single-instance: `<identifier>-sim` (see `tauri.conf.json`).
pub const SINGLE_INSTANCE_MUTEX: &str = "com.hikar131.agentcd-sim";
const READY_TIMEOUT_MS: u32 = 30_000;
const ERROR_ALREADY_EXISTS: u32 = 183;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const SYNCHRONIZE: u32 = 0x0010_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

type RawHandle = *mut c_void;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attributes: *const c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> RawHandle;
    fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> RawHandle;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> RawHandle;
    fn SetEvent(event: RawHandle) -> i32;
    fn WaitForSingleObject(handle: RawHandle, timeout: u32) -> u32;
    fn CloseHandle(handle: RawHandle) -> i32;
    fn GetLastError() -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
    fn QueryFullProcessImageNameW(
        process: RawHandle,
        flags: u32,
        path: *mut u16,
        size: *mut u32,
    ) -> i32;
}

struct Handle(RawHandle);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Handle {
    fn wait(&self, timeout: u32) -> u32 {
        unsafe { WaitForSingleObject(self.0, timeout) }
    }
}
fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
}
fn checked(handle: RawHandle) -> Result<Handle, UpdateError> {
    if handle.is_null() {
        Err(files::failure())
    } else {
        Ok(Handle(handle))
    }
}

pub fn ready_event_name(pid: u32) -> String {
    format!("Local\\AgentCD.UpdateReady.{pid}")
}

/// Holds a named mutex while no other process has it open.
pub struct InstanceClaim(#[allow(dead_code)] Handle);

impl InstanceClaim {
    /// Succeeds only while no AgentCD is running (the single-instance plugin holds the mutex).
    pub fn production() -> Result<Self, UpdateError> {
        Self::acquire(SINGLE_INSTANCE_MUTEX)
    }

    pub fn acquire(name: &str) -> Result<Self, UpdateError> {
        let name = wide(std::ffi::OsStr::new(name));
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = checked(handle)?;
        if existed {
            return Err(UpdateError::Busy);
        }
        Ok(Self(handle))
    }
}

/// Another process this one waits for, held open from before it could exit so a reused pid
/// cannot stand in for it.
pub struct Watched(Handle);

impl Watched {
    pub fn open(pid: u32) -> Option<Self> {
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        checked(unsafe { OpenProcess(SYNCHRONIZE, 0, pid) })
            .ok()
            .map(Self)
    }

    /// `true` once the process has exited, within `timeout_ms`.
    pub fn wait_exit(&self, timeout_ms: u32) -> bool {
        self.0.wait(timeout_ms) == 0
    }
}

#[derive(Clone, Debug)]
pub struct Paths {
    pub original: PathBuf,
    pub new: PathBuf,
    pub old: PathBuf,
}

impl Paths {
    pub fn from_original(original: PathBuf) -> Result<Self, UpdateError> {
        if !original.is_absolute()
            || original
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| !s.eq_ignore_ascii_case("exe"))
                .unwrap_or(true)
        {
            return Err(files::failure());
        }
        let stem = original
            .file_stem()
            .ok_or_else(files::failure)?
            .to_string_lossy();
        if stem.ends_with(".new") || stem.ends_with(".old") {
            return Err(files::failure());
        }
        Ok(Self {
            new: original.with_file_name(format!("{stem}.new.exe")),
            old: original.with_file_name(format!("{stem}.old.exe")),
            original,
        })
    }
}

pub trait FileOps {
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError>;
    /// `rename` onto an existing target in one step.
    fn replace(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError>;
    fn remove(&mut self, path: &Path) -> Result<(), UpdateError>;
}
struct RealFiles;
impl FileOps for RealFiles {
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError> {
        files::rename(from, to)
    }
    fn replace(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError> {
        files::replace(from, to)
    }
    fn remove(&mut self, path: &Path) -> Result<(), UpdateError> {
        files::remove(path)
    }
}

pub fn swap(paths: &Paths, fs: &mut impl FileOps) -> Result<(), UpdateError> {
    fs.rename(&paths.original, &paths.old)?;
    if let Err(error) = fs.rename(&paths.new, &paths.original) {
        fs.rename(&paths.old, &paths.original)?;
        let _ = fs.remove(&paths.new);
        return Err(error);
    }
    Ok(())
}

/// Puts the old version back with one replacing move. If even that fails, the new exe stays
/// launchable under the original name and `<stem>.old.exe` stays for the startup repair: there
/// is never a moment without a runnable `<stem>.exe`.
pub fn rollback(paths: &Paths, fs: &mut impl FileOps) -> Result<(), UpdateError> {
    files::safe_entry(&paths.old, false)?;
    fs.replace(&paths.old, &paths.original)
}

/// The swapped files; dropping it without a finished handoff puts the old version back.
pub struct PreparedUpdate {
    paths: Paths,
    download: PathBuf,
    size: u64,
    sha256: String,
    finished: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoffOutcome {
    Ready,
    RolledBack,
}

impl PreparedUpdate {
    pub fn prepare(
        original: PathBuf,
        download: PathBuf,
        manifest: &Manifest,
    ) -> Result<Self, UpdateError> {
        let paths = Paths::from_original(original)?;
        files::ancestors(paths.original.parent().ok_or_else(files::failure)?)?;
        files::safe_entry(&paths.original, false)?;
        files::remove(&paths.new)?;
        files::remove(&paths.old)?;
        if let Err(error) = files::copy_verified(
            &download,
            &paths.new,
            manifest.package.size,
            &manifest.package.sha256,
        ) {
            let _ = files::remove(&paths.new);
            return Err(error);
        }
        if let Err(error) = swap(&paths, &mut RealFiles) {
            let _ = files::remove(&paths.new);
            return Err(error);
        }
        Ok(Self {
            paths,
            download,
            size: manifest.package.size,
            sha256: manifest.package.sha256.clone(),
            finished: false,
        })
    }

    /// `teardown` runs once the ready event exists and before the new version starts; it must
    /// release everything the new process needs (the single-instance lock above all).
    ///
    /// The file that is started is checked against the manifest again through a handle that
    /// denies writing, renaming and deleting it, held from before `teardown` until the process
    /// has been created: bytes swapped in after the first check never run. A mismatch is a
    /// `verify` error before `teardown`, and dropping `self` puts the old version back.
    pub fn handoff(
        mut self,
        teardown: impl FnOnce() -> Result<(), UpdateError>,
    ) -> Result<HandoffOutcome, UpdateError> {
        let pid = std::process::id();
        let name = wide(std::ffi::OsStr::new(&ready_event_name(pid)));
        let raw = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let event = checked(raw)?;
        if existed {
            // Someone else made this event: it could be signalled without the new version.
            return Err(UpdateError::Replace);
        }
        let pinned = files::pin_verified(&self.paths.original, self.size, &self.sha256)?;
        teardown()?;
        let result = spawn(
            &self.paths.original,
            &[AFTER_UPDATE.into(), pid.to_string()],
        );
        // The process exists now (or never will); rollback needs to replace the file.
        drop(pinned);
        let ready = match result {
            Ok(mut child) => {
                let ready = wait_ready(&event, &mut child, READY_TIMEOUT_MS);
                if !ready {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                ready
            }
            Err(_) => false,
        };
        if ready {
            self.finished = true;
            return Ok(HandoffOutcome::Ready);
        }
        rollback(&self.paths, &mut RealFiles)?;
        self.finished = true;
        spawn(&self.paths.original, &[UPDATE_FAILED.into()])?;
        Ok(HandoffOutcome::RolledBack)
    }
}

impl Drop for PreparedUpdate {
    fn drop(&mut self) {
        if !self.finished {
            let _ = rollback(&self.paths, &mut RealFiles);
        }
        let _ = files::remove(&self.download);
    }
}

fn spawn(exe: &Path, args: &[String]) -> Result<Child, UpdateError> {
    Command::new(exe)
        .args(args)
        .current_dir(exe.parent().ok_or_else(files::failure)?)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| files::failure())
}

/// Ready only when the event fires while the new process is still alive.
fn wait_ready(event: &Handle, child: &mut Child, timeout: u32) -> bool {
    let started = std::time::Instant::now();
    loop {
        if child.try_wait().ok().flatten().is_some() {
            return false;
        }
        if event.wait(50) == 0 {
            return child.try_wait().ok().flatten().is_none();
        }
        if started.elapsed() >= Duration::from_millis(u64::from(timeout)) {
            return false;
        }
    }
}

struct Parent {
    process: Handle,
    event: Handle,
}

/// What this launch learned about an update: the handoff to answer, and whether the previous
/// attempt was rolled back.
pub struct StartupUpdate {
    parent: Mutex<Option<Parent>>,
    paths: Paths,
    signaled: AtomicBool,
    pub rolled_back: bool,
    /// Arguments for restarting from `<stem>.exe` after this launch repaired the file name.
    relaunch: Option<Vec<String>>,
}

impl StartupUpdate {
    pub fn is_after_update(&self) -> bool {
        self.parent.lock().map(|p| p.is_some()).unwrap_or(false)
    }

    /// After a self-heal rename this process still carries the old file name (`current_exe()`,
    /// and with it the login item tauri-plugin-autostart registers). `Ok(true)`: the repaired
    /// `<stem>.exe` has been started with the same arguments and this process should exit now.
    pub fn relaunch_healed(&self) -> Result<bool, UpdateError> {
        let Some(args) = &self.relaunch else {
            return Ok(false);
        };
        spawn(&self.paths.original, args)?;
        Ok(true)
    }

    /// Tells the old version this one is up, then removes `<stem>.old.exe` once it has exited.
    /// On a normal start it removes leftovers of an earlier update instead.
    pub fn signal_ready(&self) -> Result<(), UpdateError> {
        if self.signaled.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let parent = self.parent.lock().map_err(|_| UpdateError::Unknown)?.take();
        if let Some(parent) = parent {
            if unsafe { SetEvent(parent.event.0) } == 0 {
                return Err(files::failure());
            }
            let old = self.paths.old.clone();
            std::thread::spawn(move || {
                if parent.process.wait(READY_TIMEOUT_MS) == 0 {
                    files::cleanup_old(&old);
                }
            });
        } else {
            let _ = files::remove(&self.paths.new);
            let _ = files::remove(&self.paths.old);
        }
        Ok(())
    }
}

pub fn startup() -> Result<StartupUpdate, UpdateError> {
    startup_for(
        std::env::current_exe().map_err(|_| files::failure())?,
        std::env::args().collect(),
    )
}

fn image_path(process: &Handle) -> Result<PathBuf, UpdateError> {
    let mut buffer = vec![0u16; 32768];
    let mut size = buffer.len() as u32;
    if unsafe { QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut size) } == 0 {
        return Err(files::failure());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(
        &buffer[..size as usize],
    )))
}

/// The running image's current path, which follows renames (unlike `current_exe`).
pub fn current_image_path() -> Result<PathBuf, UpdateError> {
    let process =
        checked(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, std::process::id()) })?;
    image_path(&process)
}

fn startup_for(exe: PathBuf, args: Vec<String>) -> Result<StartupUpdate, UpdateError> {
    startup_with(exe, args, self_heal)
}

fn startup_with(
    exe: PathBuf,
    args: Vec<String>,
    heal: impl FnOnce(&Path) -> Result<PathBuf, UpdateError>,
) -> Result<StartupUpdate, UpdateError> {
    let recovered_old = exe
        .file_stem()
        .is_some_and(|name| name.to_string_lossy().ends_with(".old"));
    let actual = heal(&exe)?;
    let healed = actual != exe;
    let paths = Paths::from_original(actual)?;
    let after_update = args.iter().position(|a| a == AFTER_UPDATE);
    let parent = match after_update {
        Some(at) => Some(open_parent(&paths, args.get(at + 1))?),
        None => None,
    };
    // One restart at most: the restarted copy carries the marker and already has the right name.
    let relaunch = (healed && after_update.is_none() && !args.iter().any(|a| a == HEALED))
        .then(|| relaunch_args(&args, recovered_old));
    Ok(StartupUpdate {
        parent: Mutex::new(parent),
        paths,
        signaled: AtomicBool::new(false),
        rolled_back: recovered_old || args.iter().any(|a| a == UPDATE_FAILED),
        relaunch,
    })
}

/// This launch's arguments for the restarted copy; a start from `.old.exe` is still reported as
/// a rolled-back update there.
fn relaunch_args(args: &[String], recovered_old: bool) -> Vec<String> {
    let mut next: Vec<String> = args.iter().skip(1).cloned().collect();
    if recovered_old && !next.iter().any(|a| a == UPDATE_FAILED) {
        next.push(UPDATE_FAILED.into());
    }
    next.push(HEALED.into());
    next
}

/// The process that started this one must be the previous version, running as `<stem>.old.exe`.
fn open_parent(paths: &Paths, pid: Option<&String>) -> Result<Parent, UpdateError> {
    let pid: u32 = pid
        .ok_or(UpdateError::Unknown)?
        .parse()
        .map_err(|_| UpdateError::Unknown)?;
    if pid == std::process::id() || pid == 0 {
        return Err(UpdateError::Unknown);
    }
    let process =
        checked(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) })?;
    if !same_path(&image_path(&process)?, &paths.old) {
        return Err(UpdateError::Unknown);
    }
    let name = wide(std::ffi::OsStr::new(&ready_event_name(pid)));
    let event = checked(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) })?;
    Ok(Parent { process, event })
}

fn same_path(left: &Path, right: &Path) -> bool {
    let left = left
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_lowercase();
    let right = right
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_lowercase();
    left == right
}

/// Startup repair. Running as `<stem>.new.exe` or `<stem>.old.exe` without `<stem>.exe` (an update
/// interrupted between the two renames): take the original name back. Running as
/// `<stem>.old.exe` beside a newer `<stem>.exe` (the user starts the kept old version): put the old
/// version back under the original name and keep the newer file as `<stem>.new.exe`.
pub fn self_heal(exe: &Path) -> Result<PathBuf, UpdateError> {
    self_heal_with_claim(exe, &mut RealFiles, InstanceClaim::production)
}

fn self_heal_with_claim<G>(
    exe: &Path,
    operations: &mut impl FileOps,
    claim: impl FnOnce() -> Result<G, UpdateError>,
) -> Result<PathBuf, UpdateError> {
    let stem = exe
        .file_stem()
        .ok_or_else(files::failure)?
        .to_string_lossy();
    let canonical_stem = stem
        .strip_suffix(".new")
        .or_else(|| stem.strip_suffix(".old"));
    if let Some(stem) = canonical_stem {
        let _instance = claim()?;
        let original = exe.with_file_name(format!("{stem}.exe"));
        if !original.try_exists().map_err(|_| files::failure())? {
            operations.rename(exe, &original)?;
            return Ok(original);
        }
        if exe
            .file_stem()
            .is_some_and(|name| name.to_string_lossy().ends_with(".old"))
        {
            let paths = Paths::from_original(original.clone())?;
            restore_explicit_old(&paths, operations)?;
            return Ok(original);
        }
        return Err(UpdateError::Replace);
    }
    Ok(exe.to_path_buf())
}

fn restore_explicit_old(paths: &Paths, operations: &mut impl FileOps) -> Result<(), UpdateError> {
    files::safe_entry(&paths.old, false)?;
    files::safe_entry(&paths.original, false)?;
    match std::fs::symlink_metadata(&paths.new) {
        Ok(_) => return Err(UpdateError::Replace),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err(files::failure()),
    }
    operations.rename(&paths.original, &paths.new)?;
    if let Err(error) = operations.rename(&paths.old, &paths.original) {
        operations.rename(&paths.new, &paths.original)?;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// Handoffs in one test process share its pid, and so the ready event's name.
    pub(crate) static HANDOFF: Mutex<()> = Mutex::new(());

    pub(crate) fn handoff_turn() -> std::sync::MutexGuard<'static, ()> {
        HANDOFF
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn manifest_for(bytes: &[u8]) -> Manifest {
        use sha2::{Digest, Sha256};
        serde_json::from_value(serde_json::json!({"format":1,"version":"0.0.2","package":{"urls":[],"size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))},"release_page":""})).unwrap()
    }

    fn prepare_fixture() -> (tempfile::TempDir, PathBuf, PathBuf, Manifest) {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("AgentCD.exe");
        let download = dir.path().join("package.exe");
        fs::write(&original, b"old").unwrap();
        fs::write(&download, b"new").unwrap();
        (dir, original, download, manifest_for(b"new"))
    }

    #[test]
    fn prepare_swaps_in_the_verified_file_and_drop_restores_the_old_one() {
        let (_dir, original, download, manifest) = prepare_fixture();
        let prepared =
            PreparedUpdate::prepare(original.clone(), download.clone(), &manifest).unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"new");
        assert_eq!(
            fs::read(original.with_file_name("AgentCD.old.exe")).unwrap(),
            b"old"
        );
        drop(prepared);
        assert_eq!(fs::read(&original).unwrap(), b"old");
        assert!(!original.with_file_name("AgentCD.old.exe").exists());
        assert!(!original.with_file_name("AgentCD.new.exe").exists());
        assert!(!download.exists());
    }

    fn launch(extra: &[&str]) -> Vec<String> {
        std::iter::once("AgentCD".to_string())
            .chain(extra.iter().map(|s| s.to_string()))
            .collect()
    }

    fn heal_unclaimed(exe: &Path) -> Result<PathBuf, UpdateError> {
        self_heal_with_claim(exe, &mut RealFiles, || Ok(()))
    }

    #[test]
    fn a_repaired_name_restarts_once_with_the_same_arguments() {
        let (_dir, paths) = fixture();
        files::rename(&paths.original, &paths.old).unwrap();
        let started =
            startup_with(paths.old.clone(), launch(&["--autostart"]), heal_unclaimed).unwrap();
        assert!(started.rolled_back);
        assert_eq!(
            started.relaunch.as_deref(),
            Some(
                &[
                    "--autostart".to_string(),
                    UPDATE_FAILED.into(),
                    HEALED.into()
                ][..]
            )
        );
        assert_eq!(fs::read(&paths.original).unwrap(), b"old");
        // The restarted copy has the right name and never restarts again.
        let restarted = startup_with(
            paths.original.clone(),
            launch(&["--autostart", UPDATE_FAILED, HEALED]),
            heal_unclaimed,
        )
        .unwrap();
        assert!(restarted.rolled_back);
        assert!(restarted.relaunch.is_none());
        assert!(!restarted.relaunch_healed().unwrap());
    }

    #[test]
    fn the_restart_marker_stops_a_second_repair_restart() {
        let (_dir, paths) = fixture();
        fs::remove_file(&paths.original).unwrap();
        let started = startup_with(paths.new.clone(), launch(&[HEALED]), heal_unclaimed).unwrap();
        assert!(started.relaunch.is_none());
        assert!(!started.rolled_back);
        assert_eq!(fs::read(&paths.original).unwrap(), b"new");
    }

    #[test]
    fn a_repair_from_the_new_name_restarts_without_a_failure_notice() {
        let (_dir, paths) = fixture();
        fs::remove_file(&paths.original).unwrap();
        let started = startup_with(paths.new.clone(), launch(&[]), heal_unclaimed).unwrap();
        assert!(!started.rolled_back);
        assert_eq!(started.relaunch.as_deref(), Some(&[HEALED.to_string()][..]));
        let plain = startup_with(paths.original.clone(), launch(&[]), heal_unclaimed).unwrap();
        assert!(plain.relaunch.is_none());
    }

    #[test]
    fn watched_process_reports_its_exit() {
        let mut child = Command::new("cmd.exe")
            .args(["/c", "exit", "0"])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap();
        let watched = Watched::open(child.id()).unwrap();
        assert!(watched.wait_exit(10_000));
        let _ = child.wait();
        assert!(Watched::open(0).is_none());
        assert!(Watched::open(std::process::id()).is_none());
        let mut slow = Command::new("cmd.exe")
            .args(["/c", "ping", "-n", "5", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert!(!Watched::open(slow.id()).unwrap().wait_exit(50));
        let _ = slow.kill();
        let _ = slow.wait();
    }

    #[test]
    fn prepare_rejects_a_mismatched_download_before_touching_the_original() {
        let (_dir, original, download, _) = prepare_fixture();
        let wrong = manifest_for(b"other");
        assert_eq!(
            PreparedUpdate::prepare(original.clone(), download, &wrong).err(),
            Some(UpdateError::Verify)
        );
        assert_eq!(fs::read(&original).unwrap(), b"old");
        assert!(!original.with_file_name("AgentCD.new.exe").exists());
        assert!(!original.with_file_name("AgentCD.old.exe").exists());
    }

    #[test]
    fn the_running_stem_is_used_never_a_fixed_name() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_original(dir.path().join("AgentCD-portable.exe")).unwrap();
        assert!(paths.new.ends_with("AgentCD-portable.new.exe"));
        assert!(paths.old.ends_with("AgentCD-portable.old.exe"));
        for bad in ["AgentCD.old.exe", "AgentCD.new.exe", "AgentCD.com"] {
            assert!(Paths::from_original(dir.path().join(bad)).is_err(), "{bad}");
        }
        assert!(Paths::from_original(PathBuf::from("AgentCD.exe")).is_err());
    }

    #[test]
    fn current_image_path_names_the_running_test_binary() {
        assert!(same_path(
            &current_image_path().unwrap(),
            &std::env::current_exe().unwrap()
        ));
    }

    #[test]
    fn single_instance_mutex_follows_the_configured_identifier() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../../tauri.conf.json")).unwrap();
        assert_eq!(
            format!("{}-sim", config["identifier"].as_str().unwrap()),
            SINGLE_INSTANCE_MUTEX
        );
    }

    #[test]
    fn instance_claim_is_refused_while_another_holder_exists() {
        let name = format!("AgentCD.Test.Claim.{}", std::process::id());
        let first = InstanceClaim::acquire(&name).unwrap();
        assert_eq!(InstanceClaim::acquire(&name).err(), Some(UpdateError::Busy));
        drop(first);
        assert!(InstanceClaim::acquire(&name).is_ok());
    }

    #[test]
    fn startup_flags_are_read_and_a_bad_handoff_source_is_refused() {
        let (_dir, original, _, _) = prepare_fixture();
        let args = |extra: &[&str]| {
            std::iter::once("agentcd".to_string())
                .chain(extra.iter().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        };
        let plain = startup_for(original.clone(), args(&["--autostart"])).unwrap();
        assert!(!plain.rolled_back && !plain.is_after_update());
        assert!(
            startup_for(original.clone(), args(&[UPDATE_FAILED]))
                .unwrap()
                .rolled_back
        );
        let own = std::process::id().to_string();
        for bad in [
            vec![AFTER_UPDATE],
            vec![AFTER_UPDATE, "x"],
            vec![AFTER_UPDATE, "0"],
        ] {
            assert!(
                startup_for(original.clone(), args(&bad)).is_err(),
                "{bad:?}"
            );
        }
        assert!(startup_for(original.clone(), args(&[AFTER_UPDATE, &own])).is_err());
        // A live process that is not `<stem>.old.exe` is not the previous version.
        let mut other = Command::new("cmd.exe")
            .args(["/c", "ping", "-n", "3", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pid = other.id().to_string();
        assert!(startup_for(original, args(&[AFTER_UPDATE, &pid])).is_err());
        let _ = other.kill();
        let _ = other.wait();
    }

    #[test]
    fn handoff_refuses_a_ready_event_made_by_someone_else() {
        let _turn = handoff_turn();
        let (_dir, original, download, manifest) = prepare_fixture();
        let prepared = PreparedUpdate::prepare(original.clone(), download, &manifest).unwrap();
        let name = wide(std::ffi::OsStr::new(&ready_event_name(std::process::id())));
        let squatter =
            checked(unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) }).unwrap();
        let mut torn_down = false;
        assert_eq!(
            prepared
                .handoff(|| {
                    torn_down = true;
                    Ok(())
                })
                .err(),
            Some(UpdateError::Replace)
        );
        drop(squatter);
        assert!(!torn_down);
        assert_eq!(fs::read(&original).unwrap(), b"old");
    }

    #[test]
    fn failed_teardown_keeps_the_old_version() {
        let _turn = handoff_turn();
        let (_dir, original, download, manifest) = prepare_fixture();
        let prepared = PreparedUpdate::prepare(original.clone(), download, &manifest).unwrap();
        assert_eq!(
            prepared.handoff(|| Err(UpdateError::Unknown)).err(),
            Some(UpdateError::Unknown)
        );
        assert_eq!(fs::read(&original).unwrap(), b"old");
        assert!(!original.with_file_name("AgentCD.old.exe").exists());
    }

    /// Fails the `fail_at`-th rename or replace.
    struct FaultFiles {
        fail_at: usize,
        calls: usize,
    }
    impl FaultFiles {
        fn fails_now(&mut self) -> bool {
            self.calls += 1;
            self.calls == self.fail_at
        }
    }
    impl FileOps for FaultFiles {
        fn rename(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError> {
            if self.fails_now() {
                return Err(UpdateError::Replace);
            }
            files::rename(from, to)
        }
        fn replace(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError> {
            if self.fails_now() {
                return Err(UpdateError::Replace);
            }
            files::replace(from, to)
        }
        fn remove(&mut self, path: &Path) -> Result<(), UpdateError> {
            files::remove(path)
        }
    }

    #[test]
    fn a_failed_rollback_still_leaves_a_launchable_exe() {
        let (_dir, paths) = fixture();
        swap(&paths, &mut RealFiles).unwrap();
        assert!(rollback(
            &paths,
            &mut FaultFiles {
                fail_at: 1,
                calls: 0
            }
        )
        .is_err());
        assert_eq!(fs::read(&paths.original).unwrap(), b"new");
        assert_eq!(fs::read(&paths.old).unwrap(), b"old");
        // The kept old file is what the startup repair restores from.
        assert_eq!(
            self_heal_with_claim(&paths.old, &mut RealFiles, || Ok(())).unwrap(),
            paths.original
        );
        assert_eq!(fs::read(&paths.original).unwrap(), b"old");
    }

    #[test]
    fn rollback_never_removes_the_original_before_the_old_file_is_in_place() {
        struct Recording(Vec<&'static str>);
        impl FileOps for Recording {
            fn rename(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError> {
                self.0.push("rename");
                files::rename(from, to)
            }
            fn replace(&mut self, from: &Path, to: &Path) -> Result<(), UpdateError> {
                self.0.push("replace");
                files::replace(from, to)
            }
            fn remove(&mut self, path: &Path) -> Result<(), UpdateError> {
                self.0.push("remove");
                files::remove(path)
            }
        }
        let (_dir, paths) = fixture();
        swap(&paths, &mut RealFiles).unwrap();
        let mut recording = Recording(Vec::new());
        rollback(&paths, &mut recording).unwrap();
        assert_eq!(recording.0, ["replace"]);
        assert_eq!(fs::read(&paths.original).unwrap(), b"old");
        assert!(!paths.old.exists());
    }

    #[test]
    fn bytes_swapped_after_verification_are_never_started() {
        let _turn = handoff_turn();
        let (_dir, original, download, manifest) = prepare_fixture();
        let prepared = PreparedUpdate::prepare(original.clone(), download, &manifest).unwrap();
        // Same size, other bytes: what a process racing the update could drop in.
        fs::write(&original, b"bad").unwrap();
        let mut torn_down = false;
        assert_eq!(
            prepared
                .handoff(|| {
                    torn_down = true;
                    Ok(())
                })
                .err(),
            Some(UpdateError::Verify)
        );
        assert!(!torn_down, "refused before anything was torn down");
        assert_eq!(fs::read(&original).unwrap(), b"old");
        assert!(!original.with_file_name("AgentCD.old.exe").exists());
    }

    #[test]
    fn the_started_file_is_pinned_from_before_teardown() {
        let _turn = handoff_turn();
        let (_dir, original, download, manifest) = prepare_fixture();
        let prepared = PreparedUpdate::prepare(original.clone(), download, &manifest).unwrap();
        let mut swap_refused = false;
        let target = original.clone();
        let outcome = prepared.handoff(|| {
            swap_refused = fs::write(&target, b"bad").is_err();
            // Stop here: the fixture file is not a program.
            Err(UpdateError::Unknown)
        });
        assert_eq!(outcome.err(), Some(UpdateError::Unknown));
        assert!(
            swap_refused,
            "the verified file could be rewritten during teardown"
        );
        assert_eq!(fs::read(&original).unwrap(), b"old");
    }

    fn fixture() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::from_original(dir.path().join("AgentCD.exe")).unwrap();
        fs::write(&paths.original, b"old").unwrap();
        fs::write(&paths.new, b"new").unwrap();
        (dir, paths)
    }

    #[test]
    fn each_rename_failure_retains_runnable_original() {
        for fail_at in 1..=2 {
            let (_dir, paths) = fixture();
            assert!(swap(&paths, &mut FaultFiles { fail_at, calls: 0 }).is_err());
            assert_eq!(fs::read(paths.original).unwrap(), b"old");
        }
    }

    #[test]
    fn interrupt_between_renames_self_heals_from_running_old_name() {
        let (_dir, paths) = fixture();
        files::rename(&paths.original, &paths.old).unwrap();
        assert_eq!(
            self_heal_with_claim(&paths.old, &mut RealFiles, || Ok(())).unwrap(),
            paths.original
        );
        assert_eq!(fs::read(paths.original).unwrap(), b"old");
    }

    #[test]
    fn running_as_new_beside_the_original_is_refused_without_renames() {
        let (_dir, paths) = fixture();
        assert!(self_heal_with_claim(&paths.new, &mut RealFiles, || Ok(())).is_err());
        assert_eq!(fs::read(&paths.original).unwrap(), b"old");
        assert_eq!(fs::read(&paths.new).unwrap(), b"new");
    }

    #[test]
    fn completed_swap_and_failed_new_start_rolls_back_to_old_bytes() {
        let (_dir, paths) = fixture();
        swap(&paths, &mut RealFiles).unwrap();
        assert_eq!(fs::read(&paths.original).unwrap(), b"new");
        rollback(&paths, &mut RealFiles).unwrap();
        assert_eq!(fs::read(paths.original).unwrap(), b"old");
    }

    #[test]
    fn explicit_old_launch_recovers_after_the_completed_swap_was_interrupted() {
        let (_dir, paths) = fixture();
        swap(&paths, &mut RealFiles).unwrap();
        assert_eq!(
            self_heal_with_claim(&paths.old, &mut RealFiles, || Ok(())).unwrap(),
            paths.original
        );
        assert_eq!(fs::read(&paths.original).unwrap(), b"old");
        assert_eq!(fs::read(&paths.new).unwrap(), b"new");
        assert!(!paths.old.exists());
    }

    #[test]
    fn explicit_old_recovery_preserves_every_file_on_conflict_or_rename_failure() {
        for fail_at in 1..=2 {
            let (_dir, paths) = fixture();
            swap(&paths, &mut RealFiles).unwrap();
            assert!(restore_explicit_old(&paths, &mut FaultFiles { fail_at, calls: 0 }).is_err());
            assert_eq!(fs::read(&paths.original).unwrap(), b"new");
            assert_eq!(fs::read(&paths.old).unwrap(), b"old");
            assert!(!paths.new.exists());
        }
        let (_dir, paths) = fixture();
        swap(&paths, &mut RealFiles).unwrap();
        fs::write(&paths.new, b"unrecognized").unwrap();
        assert!(restore_explicit_old(&paths, &mut RealFiles).is_err());
        assert_eq!(fs::read(&paths.original).unwrap(), b"new");
        assert_eq!(fs::read(&paths.old).unwrap(), b"old");
        assert_eq!(fs::read(&paths.new).unwrap(), b"unrecognized");
    }

    #[test]
    fn active_host_prevents_every_old_recovery_rename() {
        let (_dir, paths) = fixture();
        swap(&paths, &mut RealFiles).unwrap();
        assert!(
            self_heal_with_claim::<()>(&paths.old, &mut RealFiles, || Err(UpdateError::Busy))
                .is_err()
        );
        assert_eq!(fs::read(&paths.original).unwrap(), b"new");
        assert_eq!(fs::read(&paths.old).unwrap(), b"old");
        assert!(!paths.new.exists());
    }

    #[test]
    #[ignore = "Run node tools/test-update.mjs for safe executable fixtures"]
    fn new_executable_crash_is_killed_and_old_executable_is_restored() {
        let _turn = handoff_turn();
        let fixtures = PathBuf::from(
            std::env::var("AGENTCD_UPDATE_FIXTURES").expect("Run node tools/test-update.mjs"),
        );
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("AgentCD.exe");
        let download = dir.path().join("package.exe");
        fs::copy(fixtures.join("ready.exe"), &original).unwrap();
        let bytes = fs::read(fixtures.join("crash.exe")).unwrap();
        fs::write(&download, &bytes).unwrap();
        let prepared =
            PreparedUpdate::prepare(original.clone(), download, &manifest_for(&bytes)).unwrap();
        assert_eq!(
            prepared.handoff(|| Ok(())).unwrap(),
            HandoffOutcome::RolledBack
        );
        assert_eq!(
            fs::read(original).unwrap(),
            fs::read(fixtures.join("ready.exe")).unwrap()
        );
    }
}
