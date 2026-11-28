//! Everything the UI can ask the native side to do. Inputs are validated here; errors go back as
//! short codes the UI turns into text.
use crate::app::{
    cleanup, diagnostics, external, i18n,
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
pub async fn settings_patch(app: AppHandle, patch: Map<String, Value>) -> Reply<Settings> {
    apply_settings_patch(&app, &patch)
}

/// Serialises read-modify-write of the settings across concurrent commands.
static PATCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn apply_settings_patch(app: &AppHandle, patch: &Map<String, Value>) -> Reply<Settings> {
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
    if settings::save(&shared.data, &next).is_err() {
        // Keep the system in step with the settings the UI will show again.
        if autostart_changed {
            let _ = set_autostart(before.launch_at_login);
        }
        return Err(code("saveFailed"));
    }
    *lock(&shared.settings) = next.clone();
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
    let _guard = lock(&PATCHING);
    let shared = app.state::<Shared>();
    let mut next = shared.settings();
    if next.prompted_version.as_deref() == Some(version) {
        return Ok(());
    }
    next.prompted_version = Some(version.to_string());
    settings::save(&shared.data, &next).map_err(|_| code("saveFailed"))?;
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
    }
    for source in SourceId::ALL {
        if before.sources.enabled(source) != next.sources.enabled(source) {
            shared
                .monitor
                .set_enabled(source, next.sources.enabled(source));
        }
    }
    if before.language != next.language || before.orb_visible != next.orb_visible {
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
                Some(page @ ("general" | "sources" | "about")) => Some(page),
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
    Menu::with_items(app, &[&open, &orb, &settings_item, &separator, &quit])
}

#[tauri::command]
pub fn orb_menu(app: AppHandle) -> Reply<()> {
    let window = app
        .get_webview_window(windows::ORB)
        .ok_or_else(|| code("noOrb"))?;
    let menu = app_menu(&app).map_err(|_| code("menuFailed"))?;
    window.popup_menu(&menu).map_err(|_| code("menuFailed"))
}

/// The quick menu at the pointer, for the taskbar readout (it has no web view of its own).
pub fn popup_app_menu(app: &AppHandle) {
    let owner = windows::orb_rect(app)
        .and_then(|_| app.get_webview_window(windows::ORB))
        .or_else(|| app.get_webview_window(windows::PANEL));
    if let (Some(owner), Ok(menu)) = (owner, app_menu(app)) {
        let _ = owner.popup_menu(&menu);
    }
}

pub fn on_menu_event(app: &AppHandle, id: &str) {
    match id {
        "open" => {
            let anchor = windows::orb_rect(app).map(Anchor::Orb);
            windows::show_panel(app, anchor);
        }
        "orb" => toggle_orb(app),
        "settings" => {
            windows::show_settings(app, None);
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

#[tauri::command]
pub async fn diagnostics_save(
    app: AppHandle,
    shared: State<'_, Shared>,
    note: String,
) -> Reply<SavedPackage> {
    let summary = json!({
        "app": "AgentCD",
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "createdAt": chrono::Local::now().to_rfc3339(),
        "settings": shared.settings(),
        "state": shared.monitor.snapshot(),
    });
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
pub fn data_reset(app: AppHandle) -> Reply<()> {
    // Nothing changes unless the helper that deletes the folder is running.
    cleanup::spawn_helper().map_err(|_| code("helperFailed"))?;
    // The login item would start AgentCD again and recreate the folder.
    if app.autolaunch().disable().is_err() {
        crate::log_warn!("data reset: login item could not be removed");
    }
    crate::log_info!("data reset requested; quitting");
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
