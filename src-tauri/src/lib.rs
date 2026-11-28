pub mod app;
pub mod commands;

use app::{
    i18n,
    monitor::{AppState, Monitor, Status},
    notify::{Notice, Notifier},
    paths, readers, settings,
    state::{lock, Shared, UiState},
    toast, tray, updater, windows,
};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, RunEvent};

const PROCESS_SCAN: Duration = Duration::from_secs(15);
const CLOCK_TICK: Duration = Duration::from_secs(30);

fn send_notices(app: &AppHandle, notices: Vec<Notice>) {
    if notices.is_empty() {
        return;
    }
    let settings = app.state::<Shared>().settings();
    let lang = i18n::resolve(settings.language);
    let now = chrono::Utc::now().timestamp_millis();
    for notice in notices {
        let (title, body) = match &notice {
            Notice::Reset { source, window } if settings.notify_reset => {
                i18n::reset_notice(lang, *source, &i18n::window_label(lang, window))
            }
            Notice::Low {
                source,
                window,
                remaining,
            } if settings.notify_low => {
                let reset = window
                    .resets_at_ms
                    .map(|at| i18n::reset_long(lang, settings.reset_style, at, now));
                i18n::low_notice(
                    lang,
                    *source,
                    &i18n::window_label(lang, window),
                    *remaining,
                    reset.as_deref(),
                )
            }
            _ => continue,
        };
        toast::show(app, &title, &body);
    }
}

fn on_state(app: &AppHandle, notifier: &Mutex<Notifier>, state: &AppState) {
    let _ = app.emit("agentcd://state", state);
    // Development builds can mirror the state to a file for end-to-end checks.
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("AGENTCD_DUMP_STATE") {
        let _ = std::fs::write(path, serde_json::to_vec_pretty(state).unwrap_or_default());
    }
    tray::update(app, state);
    app::taskbar::refresh(app);
    let settings = app.state::<Shared>().settings();
    let now = chrono::Utc::now().timestamp_millis();
    let mut notices = Vec::new();
    {
        let mut notifier = lock(notifier);
        for source in &state.sources {
            if !source.enabled {
                notifier.forget(source.id);
            } else if source.status == Status::Ok {
                notices.extend(notifier.observe(
                    source.id,
                    &source.windows,
                    u32::from(settings.low_threshold),
                    now,
                ));
            }
        }
    }
    send_notices(app, notices);
}

fn start_background(app: &AppHandle, notifier: Arc<Mutex<Notifier>>) {
    let handle = app.clone();
    std::thread::Builder::new()
        .name("agentcd-processes".into())
        .spawn(move || loop {
            let shared = handle.state::<Shared>();
            for (source, running) in readers::running(&shared.monitor.pid_registry()) {
                shared.monitor.set_running(source, running);
            }
            std::thread::sleep(PROCESS_SCAN);
        })
        .expect("spawn process scanner");

    let handle = app.clone();
    std::thread::Builder::new()
        .name("agentcd-clock".into())
        .spawn(move || loop {
            std::thread::sleep(CLOCK_TICK);
            let shared = handle.state::<Shared>();
            let now = chrono::Utc::now().timestamp_millis();
            // Each reader notices a passed reset on its own cadence (agy's schedule does it without
            // skipping its failure back-off), so a reset only needs telling here.
            let notices = lock(&notifier).tick(now);
            send_notices(&handle, notices);
            tray::update(&handle, &shared.monitor.snapshot());
            app::taskbar::refresh(&handle);
            windows::save_orb_position(&handle);
        })
        .expect("spawn clock");
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let autostarted = args.iter().any(|arg| arg == "--autostart");
    let data = paths::data_dir_or_temp();
    app::logging::init(&paths::logs_dir(&data));
    crate::log_info!(
        "AgentCD {} starting on {} (autostart: {autostarted})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    );
    let loaded = settings::load(&data);
    let first_run = loaded.first_run;
    let current = loaded.settings;
    // Before anything else touches the exe: repair names left by an interrupted update and pick
    // up a handoff from the previous version.
    #[cfg(windows)]
    let update_startup = match updater::startup() {
        Ok(startup) => startup,
        Err(error) => {
            crate::log_warn!("update startup check failed ({})", error.code());
            // A handoff that does not check out ends quietly; the old version rolls back.
            if !args.iter().any(|arg| arg == updater::AFTER_UPDATE) {
                app::webview_setup::message_box(i18n::update_startup_failed(
                    i18n::resolve(current.language),
                    error == updater::UpdateError::Busy,
                ));
            }
            std::process::exit(1);
        }
    };
    // A repaired name takes effect in a fresh process, so the login item registers the right file.
    #[cfg(windows)]
    match update_startup.relaunch_healed() {
        Ok(true) => {
            crate::log_info!("update: file name repaired; restarting from it");
            std::process::exit(0);
        }
        Ok(false) => {}
        Err(error) => crate::log_warn!(
            "update: restart after the name repair failed ({}); carrying on",
            error.code()
        ),
    }
    #[cfg(windows)]
    if let Err(message) = app::webview_setup::ensure(&app::webview_setup::NativeRuntime) {
        crate::log_warn!("webview2 missing and not installed");
        app::webview_setup::message_box(&message);
        return;
    }
    let updates = match updater::UpdateService::new(data.clone(), env!("CARGO_PKG_VERSION")) {
        Ok(updates) => updates,
        Err(error) => {
            // Only a malformed development `--update-manifest-url` gets here.
            crate::log_warn!("update service unavailable ({})", error.code());
            std::process::exit(2);
        }
    };
    let monitor = Monitor::new(|source| current.sources.enabled(source));
    let shared = Shared {
        data,
        settings: Mutex::new(current),
        ui: Mutex::new(UiState::default()),
        monitor,
    };

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A login-time start that finds AgentCD already running stays quiet.
            if !args.iter().any(|arg| arg == "--autostart") {
                windows::show_panel(app, None);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ));
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_notification::init());

    let app = builder
        .manage(shared)
        .manage(updates)
        .on_menu_event(|app, event| commands::on_menu_event(app, event.id.as_ref()))
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            windows::create_panel(&handle)?;
            let settings = handle.state::<Shared>().settings();
            if settings.orb_visible {
                windows::set_orb_visible(&handle, true);
            }
            tray::attach(&handle)?;

            // The taskbar readout reports clicks from its own thread; windows move on the main one.
            let taskbar_handle = handle.clone();
            handle.manage(app::taskbar::Taskbar::start(move |event| {
                let app = taskbar_handle.clone();
                let _ = taskbar_handle.run_on_main_thread(move || match event {
                    app::taskbar::Event::Clicked(rect) => {
                        windows::toggle_panel_from_tray(&app, rect)
                    }
                    app::taskbar::Event::Menu => commands::popup_app_menu(&app),
                    app::taskbar::Event::ThemeChanged => {
                        tray::update(&app, &app.state::<Shared>().monitor.snapshot());
                        app::taskbar::refresh(&app);
                    }
                });
            }));
            app::taskbar::refresh(&handle);

            let notifier = Arc::new(Mutex::new(Notifier::default()));
            let listener_handle = handle.clone();
            let listener_notifier = notifier.clone();
            let shared = handle.state::<Shared>();
            shared
                .monitor
                .set_listener(move |state| on_state(&listener_handle, &listener_notifier, state));
            for reader in readers::all(shared.monitor.pid_registry()) {
                shared.monitor.spawn(reader);
            }
            start_background(&handle, notifier);

            if first_run && !autostarted {
                let _ = settings::save(&shared.data, &settings);
                windows::show_panel(&handle, None);
                toast::show(
                    &handle,
                    "AgentCD",
                    i18n::first_run_notice(i18n::resolve(settings.language)),
                );
            }
            #[cfg(windows)]
            commands::repair_login_item(&handle);
            // Tray and readers are up: only now may the previous version step aside.
            #[cfg(windows)]
            updater::finish_startup(&handle, &update_startup);
            updater::spawn_auto_check(&handle);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::state_get,
            commands::refresh,
            commands::settings_get,
            commands::settings_patch,
            commands::window_show,
            commands::panel_hide,
            commands::panel_fit,
            commands::orb_fit,
            commands::orb_menu,
            commands::external_open,
            commands::logs_open,
            commands::diagnostics_save,
            commands::diagnostics_reveal,
            commands::data_reset,
            commands::app_info,
            commands::app_quit,
            commands::update_status,
            commands::update_check,
            commands::update_install,
            commands::update_cancel,
            commands::update_fit,
        ])
        .build(tauri::generate_context!())
        .expect("AgentCD failed to start");

    app.run(|app, event| match event {
        RunEvent::ExitRequested {
            api, code: None, ..
        } => {
            // Hiding the last window must not quit a tray app.
            api.prevent_exit();
        }
        RunEvent::Exit => {
            windows::save_orb_position(app);
            // The readout is a child of Explorer's taskbar: remove it before the process goes.
            if let Some(taskbar) = app.try_state::<app::taskbar::Taskbar>() {
                taskbar.stop();
            }
            crate::log_info!("AgentCD exiting");
        }
        _ => {}
    });
}
