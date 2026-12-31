//! Everything the UI can ask the native side to do. Inputs are validated here; errors go back as
//! short codes the UI turns into text.
use crate::app::{
    cleanup, diagnostics, external,
    history::{ClearTarget, Cleared, History, HistoryQuery, HistoryResult, Insights},
    i18n,
    monitor::AppState,
    paths,
    settings::{self, Settings},
    state::{lock, Anchor, Shared},
    tray,
    updater::{self, UpdateService, UpdateStatus},
    windows,
};
use agentcd_core::SourceId;
use serde::Serialize;
use serde_json::{json, Map, Value};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    AppHandle, Emitter, Manager, State,
};
use tauri_plugin_autostart::ManagerExt;

type Reply<T> = Result<T, String>;

fn code(code: &str) -> String {
    code.to_string()
}

#[tauri::command]
pub fn state_get(shared: State<'_, Shared>) -> AppState {
    shared.monitor.snapshot()
}

static READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn complete_handoff(accepted: bool) -> Result<(), &'static str> {
    if !accepted {
        return Err("Update handoff failed");
    }
    READY.store(true, std::sync::atomic::Ordering::Release);
    Ok(())
}

pub fn persist(data: &std::path::Path, next: &Settings) -> Reply<()> {
    require_ready()?;
    settings::save(data, next).map_err(|_| code("saveFailed"))
}

fn require_ready() -> Reply<()> {
    READY
        .load(std::sync::atomic::Ordering::Acquire)
        .then_some(())
        .ok_or_else(|| code("busy"))
}

fn require_settings(label: &str) -> Reply<()> {
    (label == windows::SETTINGS)
        .then_some(())
        .ok_or_else(|| code("denied"))
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Reply<T> + Send + 'static) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| code("unavailable"))?
}

#[tauri::command]
pub async fn insights_get(window: tauri::WebviewWindow, source: SourceId) -> Reply<Insights> {
    require_settings(window.label())?;
    blocking(move || {
        let snapshot = window.state::<Shared>().monitor.snapshot();
        let state = snapshot
            .sources
            .into_iter()
            .find(|s| s.id == source)
            .ok_or_else(|| code("unknownSource"))?;
        window.state::<History>().insights(state)
    })
    .await
}

#[tauri::command]
pub async fn share_usage(
    window: tauri::WebviewWindow,
    since: Option<String>,
    progress: tauri::ipc::Channel<u32>,
) -> Reply<crate::app::share::Report> {
    require_settings(window.label())?;
    let sources = window.state::<Shared>().settings().sources;
    let request = crate::app::share::next_request();
    blocking(move || crate::app::share::collect(since, sources, request, Some(progress))).await
}

#[tauri::command]
pub async fn share_character(
    window: tauri::WebviewWindow,
    vendor: crate::app::share::artwork::Vendor,
) -> Reply<tauri::ipc::Response> {
    require_settings(window.label())?;
    blocking(move || {
        Ok(tauri::ipc::Response::new(
            crate::app::share::artwork::pixels(vendor),
        ))
    })
    .await
}

#[tauri::command]
pub fn share_export(
    window: tauri::WebviewWindow,
    action: crate::app::share::export::Action,
    name: String,
    data: String,
) -> Reply<bool> {
    require_settings(window.label())?;
    crate::app::share::export::run(&window, action, name, data)
}

#[tauri::command]
pub fn share_preview(window: tauri::WebviewWindow, open: bool) -> Reply<()> {
    require_settings(window.label())?;
    crate::app::orb::share_preview(window.app_handle(), open);
    if !open {
        crate::app::share::next_request();
    }
    Ok(())
}

#[tauri::command]
pub async fn history_query(
    window: tauri::WebviewWindow,
    query: HistoryQuery,
) -> Reply<HistoryResult> {
    require_settings(window.label())?;
    blocking(move || window.state::<History>().query(query)).await
}

#[tauri::command]
pub async fn history_clear(window: tauri::WebviewWindow, target: ClearTarget) -> Reply<Cleared> {
    require_settings(window.label())?;
    require_ready()?;
    blocking(move || {
        let _guard = lock(&PATCHING);
        window.state::<History>().clear(target)
    })
    .await
}

#[tauri::command]
pub fn orb_interaction(window: tauri::WebviewWindow, action: String) -> Reply<()> {
    if window.label() != windows::ORB || !crate::app::orb::interact(window.app_handle(), &action) {
        return Err(code("invalidInput"));
    }
    Ok(())
}

#[tauri::command]
pub fn refresh(shared: State<'_, Shared>, source: Option<String>) -> Reply<()> {
    let source = match source.as_deref() {
        None => None,
        Some(key) => Some(SourceId::from_key(key).ok_or_else(|| code("unknownSource"))?),
    };
    shared.monitor.refresh(source);
    Ok(())
}

fn with_autostart(app: &AppHandle, mut settings: Settings) -> Settings {
    if let Ok(enabled) = app.autolaunch().is_enabled() {
        settings.launch_at_login = enabled;
    }
    settings
}

#[tauri::command]
pub fn settings_get(app: AppHandle, shared: State<'_, Shared>) -> Settings {
    with_autostart(&app, shared.settings())
}

// Commands that may create a window are async: a synchronous command runs on the main thread, and
// building a window there deadlocks on Windows.
#[tauri::command]
pub async fn settings_patch(
    window: tauri::WebviewWindow,
    patch: Map<String, Value>,
) -> Reply<Settings> {
    if patch.contains_key("historyEnabled") || patch.contains_key("historyDays") {
        require_settings(window.label())?;
        if patch.len() != 1 {
            return Err(code("invalidHistory"));
        }
    }
    blocking(move || apply_settings_patch(window.app_handle(), &patch)).await
}

/// Serialises read-modify-write of the settings across concurrent commands.
static PATCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn apply_settings_patch(app: &AppHandle, patch: &Map<String, Value>) -> Reply<Settings> {
    require_ready()?;
    let _guard = lock(&PATCHING);
    let shared = app.state::<Shared>();
    let app = app.clone();
    let before = with_autostart(&app, shared.settings());
    let next =
        settings::apply_patch(&before, patch).map_err(|error| format!("invalid:{}", error.0))?;
    let set_autostart = |enabled: bool| {
        let autolaunch = app.autolaunch();
        if enabled {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        }
    };
    let autostart_changed = next.launch_at_login != before.launch_at_login;
    if autostart_changed && set_autostart(next.launch_at_login).is_err() {
        crate::log_warn!("autostart change failed");
        return Err(code("autostartFailed"));
    }
    if persist(&shared.data, &next).is_err() {
        // Keep the system in step with the settings the UI will show again.
        if autostart_changed {
            let _ = set_autostart(before.launch_at_login);
        }
        return Err(code("saveFailed"));
    }
    if before.history_enabled != next.history_enabled
        || before.history_days != next.history_days
        || before.sources != next.sources
    {
        if let Err(err) = app.state::<History>().configure(&next) {
            let restored = persist(&shared.data, &before);
            if autostart_changed {
                let _ = set_autostart(before.launch_at_login);
            }
            restored.map_err(|_| code("saveFailed"))?;
            return Err(err);
        }
    }
    {
        let mut current = lock(&shared.settings);
        *current = next.clone();
        lock(&shared.notifier).configure(&next, chrono::Utc::now().timestamp_millis());
    }
    apply_effects(&app, &before, &next);
    Ok(next)
}

/// What tauri-plugin-autostart (auto-launch 0.5) writes after the exe path, unquoted:
/// `<exe> --autostart`.
#[cfg_attr(not(windows), allow(dead_code))]
const LOGIN_ARGS: &str = "--autostart";

/// The exe path in a login item value; `None` for a value in any other shape.
#[cfg_attr(not(windows), allow(dead_code))]
fn login_item_exe(value: &str) -> Option<&str> {
    let path = value.trim().strip_suffix(LOGIN_ARGS)?.trim_end();
    let path = path
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(path);
    (!path.is_empty() && !path.contains('"')).then_some(path)
}

/// The login item value for `exe`, in the plugin's own format.
#[cfg_attr(not(windows), allow(dead_code))]
fn login_item_value(exe: &str) -> String {
    format!("{exe} {LOGIN_ARGS}")
}

/// Windows paths: case-insensitive, either slash, with or without the `\\?\` prefix.
#[cfg_attr(not(windows), allow(dead_code))]
fn same_exe(left: &str, right: &str) -> bool {
    let normal = |path: &str| {
        path.trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .to_lowercase()
    };
    normal(left) == normal(right)
}

/// A login item keeps the path it was registered with. When the exe has moved since (a portable
/// copy run from elsewhere), the existing item is pointed at this exe. Only the `Run` value is
/// rewritten: Task Manager's on/off choice (`StartupApproved`) stays as the user left it, and a
/// missing value is never created. Development builds leave the item alone.
#[cfg(windows)]
pub fn repair_login_item(app: &AppHandle) {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
        RegKey,
    };
    if cfg!(debug_assertions) || !app.state::<Shared>().settings().launch_at_login {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    // The same spelling the plugin registers: `current_exe().display()`.
    let exe = exe.display().to_string();
    let name = app.package_info().name.clone();
    let Ok(run) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        KEY_READ | KEY_SET_VALUE,
    ) else {
        return;
    };
    let Ok(value) = run.get_value::<String, _>(&name) else {
        return;
    };
    match login_item_exe(&value) {
        Some(registered) if !same_exe(registered, &exe) => {
            if run.set_value(&name, &login_item_value(&exe)).is_ok() {
                crate::log_info!("login item moved to the running exe");
            } else {
                crate::log_warn!("login item could not be moved to the running exe");
            }
        }
        _ => {}
    }
}

/// Stores the version the update window opened for (not patchable from the UI).
pub fn record_prompted_version(app: &AppHandle, version: &str) -> Reply<()> {
    require_ready()?;
    let _guard = lock(&PATCHING);
    let shared = app.state::<Shared>();
    let mut next = shared.settings();
    if next.prompted_version.as_deref() == Some(version) {
        return Ok(());
    }
    next.prompted_version = Some(version.to_string());
    persist(&shared.data, &next)?;
    *lock(&shared.settings) = next;
    let _ = app.emit("agentcd://settings", with_autostart(app, shared.settings()));
    Ok(())
}

fn apply_effects(app: &AppHandle, before: &Settings, next: &Settings) {
    let shared = app.state::<Shared>();
    if before.appearance != next.appearance {
        windows::apply_theme(app, next.appearance);
    }
    if before.orb_visible != next.orb_visible {
        windows::set_orb_visible(app, next.orb_visible);
    } else if before.orb_mode != next.orb_mode
        || before.edge_auto_hide != next.edge_auto_hide
        || before.sources != next.sources
    {
        crate::app::orb::refresh_layout(app);
    }
    for source in SourceId::ALL {
        if before.sources.enabled(source) != next.sources.enabled(source) {
            shared
                .monitor
                .set_enabled(source, next.sources.enabled(source));
        }
    }
    if before.language != next.language
        || before.orb_visible != next.orb_visible
        || before.edge_auto_hide != next.edge_auto_hide
    {
        tray::refresh_menu(app);
    }
    tray::update(app, &shared.monitor.snapshot());
    crate::app::taskbar::refresh(app);
    let _ = app.emit("agentcd://settings", next);
}

#[tauri::command]
pub async fn window_show(app: AppHandle, target: String, page: Option<String>) -> Reply<()> {
    match target.as_str() {
        "panel" => {
            let anchor = windows::orb_rect(&app).map(Anchor::Orb);
            windows::show_panel(&app, anchor);
        }
        "settings" => {
            let page = match page.as_deref() {
                None => None,
                Some(page) if crate::app::share::menu::IDS.contains(&page) => Some(page),
                Some(
                    page @ ("overview" | "history" | "habits" | "notifications" | "general"
                    | "sources" | "about"),
                ) => Some(page),
                Some(_) => return Err(code("unknownPage")),
            };
            if !windows::show_settings(&app, page) {
                return Err(code("windowFailed"));
            }
        }
        "update" => {
            if !windows::show_update(&app, true) {
                return Err(code("windowFailed"));
            }
        }
        _ => return Err(code("unknownWindow")),
    }
    Ok(())
}

// ---------------------------------------------------------------- update
// A refused request (another step running, no verified update) rejects with the `UpdateError`
// code and leaves the status alone; every other outcome is in the returned `UpdateStatus`.

#[tauri::command]
pub fn update_status(service: State<'_, UpdateService>) -> UpdateStatus {
    service.snapshot()
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Reply<UpdateStatus> {
    tauri::async_runtime::spawn_blocking(move || updater::check_manual(&app))
        .await
        .map_err(|_| code("unknown"))?
        .map_err(|error| code(error.code()))
}

/// Windows: does not return when the new version takes over (this process exits).
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Reply<UpdateStatus> {
    tauri::async_runtime::spawn_blocking(move || updater::install(&app))
        .await
        .map_err(|_| code("unknown"))?
        .map_err(|error| code(error.code()))
}

#[tauri::command]
pub fn update_cancel(app: AppHandle) -> bool {
    updater::cancel(&app)
}

#[tauri::command]
pub fn update_fit(app: AppHandle, height: f64) -> Reply<()> {
    if !height.is_finite() {
        return Err(code("invalidSize"));
    }
    windows::fit_update(&app, height);
    Ok(())
}

#[tauri::command]
pub fn panel_hide(app: AppHandle) {
    windows::hide_panel(&app);
}

#[tauri::command]
pub fn panel_fit(app: AppHandle, height: f64) -> Reply<()> {
    if !height.is_finite() {
        return Err(code("invalidSize"));
    }
    windows::fit_panel(&app, height);
    Ok(())
}

#[tauri::command]
pub fn orb_fit(app: AppHandle, width: f64, height: f64) -> Reply<()> {
    if !width.is_finite() || !height.is_finite() {
        return Err(code("invalidSize"));
    }
    windows::fit_orb(&app, width, height);
    Ok(())
}

pub fn toggle_orb(app: &AppHandle) {
    let visible = app.state::<Shared>().settings().orb_visible;
    let mut patch = Map::new();
    patch.insert("orbVisible".into(), Value::Bool(!visible));
    let _ = apply_settings_patch(app, &patch);
}

/// The quick menu shared by the tray, the orb and the taskbar readout.
fn app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let settings = app.state::<Shared>().settings();
    let text = i18n::menu(i18n::resolve(settings.language));
    let share = crate::app::share::menu::build(app, i18n::resolve(settings.language))?;
    let open = MenuItem::with_id(app, "open", text.open_panel, true, None::<&str>)?;
    let orb_text = if settings.orb_visible {
        text.hide_orb
    } else {
        text.show_orb
    };
    let orb = MenuItem::with_id(app, "orb", orb_text, true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "settings", text.settings, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", text.quit, true, None::<&str>)?;
    if settings.edge_auto_hide {
        let item = MenuItem::with_id(
            app,
            "disable_edge_hide",
            text.disable_edge_hide,
            true,
            None::<&str>,
        )?;
        Menu::with_items(
            app,
            &[
                &open,
                &share,
                &orb,
                &item,
                &settings_item,
                &separator,
                &quit,
            ],
        )
    } else {
        Menu::with_items(
            app,
            &[&open, &share, &orb, &settings_item, &separator, &quit],
        )
    }
}

#[tauri::command]
pub fn share_menu(window: tauri::WebviewWindow) -> Reply<()> {
    if !matches!(window.label(), windows::PANEL | windows::SETTINGS) {
        return Err(code("denied"));
    }
    let lang = i18n::resolve(window.state::<Shared>().settings().language);
    let menu = crate::app::share::menu::build(window.app_handle(), lang)
        .map_err(|_| code("menuFailed"))?;
    window.popup_menu(&menu).map_err(|_| code("menuFailed"))
}

#[tauri::command]
pub fn orb_menu(app: AppHandle) -> Reply<()> {
    let window = app
        .get_webview_window(windows::ORB)
        .ok_or_else(|| code("noOrb"))?;
    let menu = app_menu(&app).map_err(|_| code("menuFailed"))?;
    let _menu = crate::app::orb::hold_menu(&app);
    window.popup_menu(&menu).map_err(|_| code("menuFailed"))
}

/// The quick menu at the pointer, for the taskbar readout (it has no web view of its own).
pub fn popup_app_menu(app: &AppHandle) {
    let owner = windows::orb_rect(app)
        .and_then(|_| app.get_webview_window(windows::ORB))
        .or_else(|| app.get_webview_window(windows::PANEL));
    if let (Some(owner), Ok(menu)) = (owner, app_menu(app)) {
        let _menu = crate::app::orb::hold_menu(app);
        let _ = owner.popup_menu(&menu);
    }
}

pub fn on_menu_event(app: &AppHandle, id: &str) {
    match id {
        id if crate::app::share::menu::IDS.contains(&id) => {
            windows::show_settings(app, Some(id));
        }
        "open" => {
            let anchor = windows::orb_rect(app).map(Anchor::Orb);
            windows::show_panel(app, anchor);
        }
        "orb" => toggle_orb(app),
        "disable_edge_hide" => {
            let mut patch = Map::new();
            patch.insert("edgeAutoHide".into(), Value::Bool(false));
            let _ = apply_settings_patch(app, &patch);
        }
        "overview" | "history" | "notifications" | "habits" => {
            windows::show_settings(app, Some(id));
        }
        "settings" => {
            windows::show_settings(app, Some("general"));
        }
        "quit" => quit(app),
        _ => {}
    }
}

#[tauri::command]
pub fn external_open(id: String) -> Reply<()> {
    external::open(&id).map_err(code)
}

#[tauri::command]
pub fn logs_open(shared: State<'_, Shared>) -> Reply<()> {
    let dir = paths::logs_dir(&shared.data);
    let _ = std::fs::create_dir_all(&dir);
    open::that_detached(&dir).map_err(|_| code("openFailed"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedPackage {
    path: String,
    file_name: String,
}

fn diagnostic_summary(state: &AppState) -> Value {
    json!({
        "app": "AgentCD",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "createdAt": chrono::Local::now().to_rfc3339(),
        "sources": state.sources.iter().map(|source| json!({
            "id":source.id,
            "enabled":source.enabled,
            "status":source.status,
            "origin":source.origin,
            "errorKind":source.error.as_ref().map(|error|error.kind),
        })).collect::<Vec<_>>(),
    })
}

#[tauri::command]
pub async fn diagnostics_save(
    app: AppHandle,
    shared: State<'_, Shared>,
    note: String,
) -> Reply<SavedPackage> {
    let summary = diagnostic_summary(&shared.monitor.snapshot());
    let bytes = diagnostics::build(&note, &summary, &paths::logs_dir(&shared.data))
        .map_err(|_| code("buildFailed"))?;
    let folder = app
        .path()
        .desktop_dir()
        .unwrap_or_else(|_| shared.data.clone());
    let saved = diagnostics::save(&folder, &bytes).map_err(|_| code("saveFailed"))?;
    crate::log_info!("diagnostic package saved ({} bytes)", bytes.len());
    lock(&shared.ui).last_diagnostics = Some(saved.path.clone());
    Ok(SavedPackage {
        path: saved.path.to_string_lossy().into_owned(),
        file_name: saved.file_name,
    })
}

#[tauri::command]
pub fn diagnostics_reveal(shared: State<'_, Shared>) -> Reply<()> {
    let path = lock(&shared.ui)
        .last_diagnostics
        .clone()
        .ok_or_else(|| code("nothingSaved"))?;
    if !path.is_file() {
        return Err(code("missing"));
    }
    diagnostics::reveal(&path).map_err(|_| code("openFailed"))
}

#[tauri::command]
pub fn data_reset(app: AppHandle, window: tauri::WebviewWindow) -> Reply<()> {
    // Nothing changes unless the helper that deletes the folder is running.
    require_ready()?;
    require_settings(window.label())?;
    let lang = i18n::resolve(app.state::<Shared>().settings().language);
    cleanup::spawn_helper(lang).map_err(|_| code("helperFailed"))?;
    // The login item would start AgentCD again and recreate the folder.
    if app.autolaunch().disable().is_err() {
        crate::log_warn!("data reset: login item could not be removed");
    }
    crate::log_info!("data reset requested; quitting");
    app.state::<History>().shutdown();
    app.state::<Shared>().monitor.stop();
    app.exit(0);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    platform: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
    }
}

pub fn quit(app: &AppHandle) {
    windows::save_orb_position(app);
    app.state::<Shared>().monitor.stop();
    app.exit(0);
}

#[tauri::command]
pub fn app_quit(app: AppHandle) {
    quit(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_only_export_source_health() {
        use crate::app::monitor::{ErrorInfo, ErrorKind, Monitor, Status};
        use agentcd_core::{QuotaWindow, WindowKind};

        let mut state = Monitor::new(|_| true).snapshot();
        let source = &mut state.sources[0];
        source.status = Status::Ok;
        source.observed_ms = Some(123456789);
        source.plan = Some("private-plan".into());
        source.error = Some(ErrorInfo {
            kind: ErrorKind::Environment,
            code: "private-code".into(),
        });
        source.windows.push(QuotaWindow {
            kind: WindowKind::SevenDay,
            name: Some("private-model".into()),
            minutes: Some(10080),
            used_percent: 23.45,
            resets_at_ms: Some(987654321),
            reset_estimated: false,
        });
        let summary = diagnostic_summary(&state);
        assert_eq!(summary.as_object().unwrap().len(), 6);
        assert_eq!(
            summary["sources"][0],
            json!({
                "id": state.sources[0].id,
                "enabled": true,
                "status": "ok",
                "origin": null,
                "errorKind": "environment"
            })
        );
        assert!(!summary.to_string().contains("private-"));
    }

    #[test]
    fn failed_handoff_keeps_legacy_preferences_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let bytes = br#"{"schemaVersion":1,"notifyLow":false,"lowThreshold":10}"#;
        std::fs::write(&path, bytes).unwrap();
        let candidate = settings::load(dir.path()).settings;
        assert_eq!(candidate.schema_version, 2);
        assert!(complete_handoff(false).is_err());
        assert_eq!(persist(dir.path(), &candidate), Err(code("busy")));
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn only_the_settings_window_can_access_history() {
        assert!(require_settings("settings").is_ok());
        for label in ["panel", "update", "orb", "", "settings-x"] {
            assert!(require_settings(label).is_err());
        }
    }

    #[test]
    fn login_item_format_matches_the_autostart_plugin() {
        let exe = r"D:\Tools\AgentCD\AgentCD.exe";
        // auto-launch 0.5: `format!("{} {}", app_path, args.join(" "))`, args `["--autostart"]`.
        assert_eq!(
            login_item_value(exe),
            format!("{} {}", exe, ["--autostart"].join(" "))
        );
        assert_eq!(login_item_exe(&login_item_value(exe)), Some(exe));
        let spaced = r"C:\Program Files\AgentCD\AgentCD.exe";
        assert_eq!(login_item_exe(&login_item_value(spaced)), Some(spaced));
        assert_eq!(
            login_item_exe(&format!("\"{spaced}\" --autostart")),
            Some(spaced)
        );
    }

    #[test]
    fn login_items_in_another_shape_are_left_alone() {
        for value in [
            "",
            "--autostart",
            r"D:\AgentCD.exe",
            r"D:\AgentCD.exe --minimized",
            r#""D:\AgentCD.exe --autostart"#,
            r#"cmd /c "D:\AgentCD.exe" --autostart"#,
        ] {
            assert_eq!(login_item_exe(value), None, "{value}");
        }
    }

    #[test]
    fn exe_paths_compare_like_windows_does() {
        let exe = r"D:\Tools\AgentCD.exe";
        assert!(same_exe(exe, r"d:\tools\agentcd.EXE"));
        assert!(same_exe(exe, r"\\?\D:\Tools\AgentCD.exe"));
        assert!(same_exe(exe, "D:/Tools/AgentCD.exe"));
        assert!(!same_exe(exe, r"E:\Tools\AgentCD.exe"));
        assert!(!same_exe(exe, r"D:\Tools\AgentCD.old.exe"));
    }
}
