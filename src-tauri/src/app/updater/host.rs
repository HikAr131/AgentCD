//! The app side of updating: the `agentcd://update` event, the update window, the automatic
//! check, the Windows handoff and the notices after a restart.
use super::{UpdateError, UpdateService, UpdateState, UpdateStatus, Version};
use crate::app::{state::Shared, windows};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT: &str = "agentcd://update";
const AUTO_CHECK_DELAY: Duration = Duration::from_secs(8);

pub fn emit(app: &AppHandle, status: &UpdateStatus) {
    let _ = app.emit(EVENT, status);
}

/// The automatic check opens the update window once per new version: only for a version higher
/// than the one it last opened for (a pulled release never brings a lower one back).
pub fn should_prompt(status: &UpdateStatus, prompted: Option<&str>) -> bool {
    if status.state != UpdateState::Available {
        return false;
    }
    let Some(candidate) = status
        .version
        .as_deref()
        .and_then(|version| Version::parse(version).ok())
    else {
        return false;
    };
    prompted
        .and_then(|version| Version::parse(version).ok())
        .is_none_or(|previous| candidate > previous)
}

/// The update window stays open while a download or install runs: it holds the only cancel
/// button. The handoff destroys it without asking.
pub fn may_close_window(state: UpdateState) -> bool {
    !matches!(state, UpdateState::Downloading | UpdateState::Installing)
}

/// Records the version first, so a window that fails to open is not retried on every launch.
/// `focus` is true only for a check the user started (see `windows::show_update`).
fn present(app: &AppHandle, status: &UpdateStatus, focus: bool) {
    if let Some(version) = &status.version {
        if crate::commands::record_prompted_version(app, version).is_err() {
            crate::log_warn!("update: prompted version not saved");
        }
    }
    windows::show_update(app, focus);
}

/// One silent check per launch, a few seconds after startup.
pub fn spawn_auto_check(app: &AppHandle) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("agentcd-update".into())
        .spawn(move || {
            std::thread::sleep(AUTO_CHECK_DELAY);
            let service = handle.state::<UpdateService>();
            let Ok(status) = service.check(false, |status| emit(&handle, &status)) else {
                return;
            };
            let prompted = handle.state::<Shared>().settings().prompted_version;
            if should_prompt(&status, prompted.as_deref()) {
                present(&handle, &status, false);
            }
        });
    if spawned.is_err() {
        crate::log_warn!("update: automatic check could not start");
    }
}

/// The About page's check. A newer version opens the update window as well.
pub fn check_manual(app: &AppHandle) -> Result<UpdateStatus, UpdateError> {
    let status = app
        .state::<UpdateService>()
        .check(true, |status| emit(app, &status))?;
    if status.state == UpdateState::Available {
        present(app, &status, true);
    }
    Ok(status)
}

pub fn cancel(app: &AppHandle) -> bool {
    let service = app.state::<UpdateService>();
    let cancelled = service.cancel_download();
    emit(app, &service.snapshot());
    cancelled
}

/// Windows: download, verify, swap and hand over. Returns only when the update did not go
/// ahead (cancelled, failed, or refused before teardown); a handoff ends this process.
#[cfg(windows)]
pub fn install(app: &AppHandle) -> Result<UpdateStatus, UpdateError> {
    use super::HandoffOutcome;
    use std::sync::atomic::{AtomicBool, Ordering};
    let service = app.state::<UpdateService>();
    let version = service.installable_version()?;
    let prepared = match service.prepare_install_with_status(&version, |status| emit(app, &status))
    {
        Ok(Some(prepared)) => prepared,
        Ok(None) | Err(_) => return Ok(service.snapshot()),
    };
    let torn_down = AtomicBool::new(false);
    let outcome = prepared.handoff(|| {
        let browsers = browser_processes(app);
        teardown(app)?;
        torn_down.store(true, Ordering::SeqCst);
        wait_for_browsers(&browsers);
        Ok(())
    });
    match outcome {
        Ok(HandoffOutcome::Ready) => {
            crate::log_info!("update: v{version} is running; exiting");
            std::process::exit(0);
        }
        Ok(HandoffOutcome::RolledBack) => {
            crate::log_warn!("update: v{version} did not get ready; previous version restored");
            std::process::exit(0);
        }
        Err(error) if torn_down.load(Ordering::SeqCst) => {
            // Tray and single-instance lock are gone: this process cannot carry on.
            crate::log_warn!("update: handoff failed after teardown ({})", error.code());
            std::process::exit(1);
        }
        Err(error) => {
            crate::log_warn!("update: handoff refused ({})", error.code());
            service.finish_install(Some(error));
            let status = service.snapshot();
            emit(app, &status);
            Ok(status)
        }
    }
}

/// Releases what the new version needs before it starts. Runs on the main thread: the
/// single-instance window can only be destroyed by the thread that created it. The windows are
/// destroyed, not hidden, so their WebView2 browser process can exit; destroying the last one
/// asks to exit with no code, which `lib.rs` prevents.
#[cfg(windows)]
fn teardown(app: &AppHandle) -> Result<(), UpdateError> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        windows::save_orb_position(&handle);
        handle.state::<Shared>().monitor.stop();
        if let Some(taskbar) = handle.try_state::<crate::app::taskbar::Taskbar>() {
            taskbar.stop();
        }
        crate::app::tray::detach(&handle);
        for window in handle.webview_windows().values() {
            let _ = window.destroy();
        }
        tauri_plugin_single_instance::destroy(&handle);
        let _ = sender.send(());
    })
    .map_err(|_| UpdateError::Unknown)?;
    receiver.recv().map_err(|_| UpdateError::Unknown)
}

#[cfg(windows)]
const BROWSER_EXIT: Duration = Duration::from_secs(5);

/// This process's WebView2 browser processes, held open before the windows go so their pids
/// cannot be reused meanwhile.
#[cfg(windows)]
fn browser_processes(app: &AppHandle) -> Vec<super::transaction::Watched> {
    let mut pids: Vec<u32> = Vec::new();
    for window in app.webview_windows().into_values() {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let asked = window.with_webview(move |webview| {
            let mut pid = 0u32;
            let read = unsafe { webview.controller().CoreWebView2() }
                .and_then(|core| unsafe { core.BrowserProcessId(&mut pid) });
            let _ = sender.send(read.is_ok().then_some(pid));
        });
        if asked.is_err() {
            continue;
        }
        if let Ok(Some(pid)) = receiver.recv_timeout(Duration::from_secs(2)) {
            if !pids.contains(&pid) {
                pids.push(pid);
            }
        }
    }
    let watched: Vec<_> = pids
        .into_iter()
        .filter_map(super::transaction::Watched::open)
        .collect();
    if watched.is_empty() {
        crate::log_warn!("update: WebView2 browser process unknown; not waiting for it");
    }
    watched
}

/// A new version with other WebView2 options cannot start against a browser process that is
/// still running for this one. After the bound the handoff goes ahead: a new version that then
/// fails to start is rolled back.
#[cfg(windows)]
fn wait_for_browsers(browsers: &[super::transaction::Watched]) {
    let deadline = std::time::Instant::now() + BROWSER_EXIT;
    for browser in browsers {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if !browser.wait_exit(u32::try_from(left.as_millis()).unwrap_or(u32::MAX)) {
            crate::log_warn!(
                "update: WebView2 still running after {} s; starting the new version anyway",
                BROWSER_EXIT.as_secs()
            );
            return;
        }
    }
}

/// macOS: the verified update is installed by hand from the release page. Same precondition as
/// on Windows: a verified manifest newer than this version is held.
#[cfg(not(windows))]
pub fn install(app: &AppHandle) -> Result<UpdateStatus, UpdateError> {
    let service = app.state::<UpdateService>();
    service.installable_version()?;
    crate::app::external::open("releases").map_err(|_| UpdateError::Unknown)?;
    Ok(service.snapshot())
}

/// End of setup: answers the old version's handoff (or tidies leftovers) and tells the user how
/// the last update went.
#[cfg(windows)]
pub fn finish_startup(app: &AppHandle, startup: &super::StartupUpdate) -> bool {
    use crate::app::{i18n, toast};
    let lang = i18n::resolve(app.state::<Shared>().settings().language);
    let after_update = startup.is_after_update();
    match startup.signal_ready() {
        Ok(()) if after_update => {
            crate::log_info!("update: now running v{}", env!("CARGO_PKG_VERSION"));
            toast::show(
                app,
                "AgentCD",
                &i18n::update_done(lang, env!("CARGO_PKG_VERSION")),
            );
        }
        Ok(()) => {}
        Err(error) => {
            crate::log_warn!("update: ready signal failed ({})", error.code());
            return !after_update;
        }
    }
    if startup.rolled_back {
        crate::log_warn!("update: running the previous version after a failed update");
        toast::show(app, "AgentCD", i18n::update_failed(lang));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: UpdateState, version: Option<&str>) -> UpdateStatus {
        UpdateStatus {
            state,
            version: version.map(str::to_string),
            ..UpdateStatus::initial("0.0.1")
        }
    }

    #[test]
    fn each_new_version_prompts_once() {
        let available = status(UpdateState::Available, Some("0.0.3"));
        assert!(should_prompt(&available, None));
        assert!(should_prompt(&available, Some("0.0.2")));
        assert!(!should_prompt(&available, Some("0.0.3")));
        assert!(!should_prompt(&available, Some("v0.0.3")));
        assert!(should_prompt(&available, Some("garbage")));
        // 0.0.4 was offered, then pulled: 0.0.3 must not prompt again.
        assert!(!should_prompt(&available, Some("0.0.4")));
        assert!(!should_prompt(&available, Some("0.1")));
        assert!(should_prompt(
            &status(UpdateState::Available, Some("0.0.10")),
            Some("0.0.9")
        ));
        for state in [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::UpToDate,
            UpdateState::Downloading,
            UpdateState::Installing,
            UpdateState::Error,
        ] {
            assert!(
                !should_prompt(&status(state, Some("0.0.3")), None),
                "{state:?}"
            );
        }
        assert!(!should_prompt(&status(UpdateState::Available, None), None));
    }

    #[test]
    fn the_update_window_closes_except_while_downloading_or_installing() {
        for state in [
            UpdateState::Idle,
            UpdateState::Checking,
            UpdateState::UpToDate,
            UpdateState::Available,
            UpdateState::Error,
        ] {
            assert!(may_close_window(state), "{state:?}");
        }
        assert!(!may_close_window(UpdateState::Downloading));
        assert!(!may_close_window(UpdateState::Installing));
    }
}
