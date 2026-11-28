//! The windows: the tray panel, the floating orb, the settings window and the update window.
use crate::app::{
    paths,
    placement::{self, Rect},
    settings::Appearance,
    state::{lock, Anchor, Shared},
    window_state,
};
use serde_json::json;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Theme, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

pub const PANEL: &str = "panel";
pub const ORB: &str = "orb";
pub const SETTINGS: &str = "settings";
pub const UPDATE: &str = "update";

const PANEL_WIDTH: f64 = 360.0;
const PANEL_MIN_HEIGHT: f64 = 120.0;
const PANEL_MAX_HEIGHT: f64 = 560.0;
const SETTINGS_SIZE: (f64, f64) = (720.0, 480.0);
const UPDATE_WIDTH: f64 = 420.0;
const UPDATE_HEIGHT: f64 = 240.0;
const UPDATE_MIN_HEIGHT: f64 = 180.0;
const UPDATE_MAX_HEIGHT: f64 = 520.0;
const GAP: f64 = 12.0;
/// A tray click right after the panel lost focus to that same click closes it, not reopens it.
const REOPEN_GUARD: Duration = Duration::from_millis(350);

pub fn theme(appearance: Appearance) -> Option<Theme> {
    match appearance {
        Appearance::System => None,
        Appearance::Light => Some(Theme::Light),
        Appearance::Dark => Some(Theme::Dark),
    }
}

fn builder<'a>(
    app: &'a AppHandle,
    label: &'a str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    builder_at(app, label, "index.html")
}

/// `page` is the document to load; a query such as `?page=sources` is read by the UI at start.
fn builder_at<'a>(
    app: &'a AppHandle,
    label: &'a str,
    page: &str,
) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let shared = app.state::<Shared>();
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("AgentCD")
        .visible(false)
        .theme(theme(shared.settings().appearance));
    #[cfg(windows)]
    let builder = builder.data_directory(paths::webview_dir(&shared.data));
    #[cfg(not(windows))]
    let _ = paths::webview_dir;
    // Development builds only: expose DevTools on a loopback port for end-to-end checks.
    #[cfg(all(windows, debug_assertions))]
    let builder = match std::env::var("AGENTCD_DEVTOOLS_PORT").ok().and_then(|port| port.parse::<u16>().ok()) {
        Some(port) => builder.additional_browser_args(&format!(
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"
        )),
        None => builder,
    };
    builder
}

fn work_areas(app: &AppHandle) -> Vec<Rect> {
    app.available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|monitor| {
            let area = monitor.work_area();
            Rect {
                x: f64::from(area.position.x),
                y: f64::from(area.position.y),
                width: f64::from(area.size.width),
                height: f64::from(area.size.height),
            }
        })
        .collect()
}

fn work_area_at(app: &AppHandle, x: f64, y: f64) -> Option<Rect> {
    let areas = work_areas(app);
    let monitor = app
        .monitor_from_point(x, y)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())?;
    let area = monitor.work_area();
    let rect = Rect {
        x: f64::from(area.position.x),
        y: f64::from(area.position.y),
        width: f64::from(area.size.width),
        height: f64::from(area.size.height),
    };
    Some(
        areas
            .into_iter()
            .find(|candidate| *candidate == rect)
            .unwrap_or(rect),
    )
}

fn primary_work_area(app: &AppHandle) -> Option<Rect> {
    let monitor = app.primary_monitor().ok().flatten()?;
    let area = monitor.work_area();
    Some(Rect {
        x: f64::from(area.position.x),
        y: f64::from(area.position.y),
        width: f64::from(area.size.width),
        height: f64::from(area.size.height),
    })
}

// ---------------------------------------------------------------- panel

pub fn create_panel(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(PANEL) {
        return Ok(window);
    }
    let window = builder(app, PANEL)
        .inner_size(PANEL_WIDTH, 420.0)
        .resizable(false)
        .decorations(false)
        .shadow(true)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            hide_panel(&handle);
        }
    });
    Ok(window)
}

fn place_panel(app: &AppHandle, window: &WebviewWindow) {
    let Ok(size) = window.outer_size() else {
        return;
    };
    let size = (f64::from(size.width), f64::from(size.height));
    let anchor = lock(&app.state::<Shared>().ui).panel_anchor;
    let scale = window.scale_factor().unwrap_or(1.0);
    let gap = GAP * scale;
    let origin = match anchor {
        Some(Anchor::Tray(rect)) | Some(Anchor::Orb(rect)) => {
            work_area_at(app, rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
                .map(|work| placement::panel_origin(size, rect, work, gap))
        }
        None => primary_work_area(app).map(|work| placement::corner_origin(size, work, gap)),
    };
    if let Some((x, y)) = origin {
        let _ = window.set_position(PhysicalPosition::new(x as i32, y as i32));
    }
}

pub fn show_panel(app: &AppHandle, anchor: Option<Anchor>) {
    let Ok(window) = create_panel(app) else {
        return;
    };
    {
        let shared = app.state::<Shared>();
        let mut ui = lock(&shared.ui);
        if anchor.is_some() {
            ui.panel_anchor = anchor;
        } else if ui.panel_anchor.is_none() {
            ui.panel_anchor = ui.tray_rect.map(Anchor::Tray);
        }
    }
    place_panel(app, &window);
    let _ = window.show();
    let _ = window.set_focus();
    let _ = app.emit_to(PANEL, "agentcd://panel-shown", ());
    app.state::<Shared>().monitor.panel_opened();
}

pub fn hide_panel(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(PANEL) {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
            lock(&app.state::<Shared>().ui).panel_hidden_at = Some(Instant::now());
        }
    }
}

pub fn toggle_panel_from_tray(app: &AppHandle, rect: Rect) {
    let visible = app
        .get_webview_window(PANEL)
        .is_some_and(|window| window.is_visible().unwrap_or(false));
    let recently_hidden = {
        let shared = app.state::<Shared>();
        let mut ui = lock(&shared.ui);
        ui.tray_rect = Some(rect);
        ui.panel_hidden_at
            .is_some_and(|at| at.elapsed() < REOPEN_GUARD)
    };
    if visible {
        hide_panel(app);
    } else if !recently_hidden {
        show_panel(app, Some(Anchor::Tray(rect)));
    }
}

pub fn fit_panel(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(PANEL) else {
        return;
    };
    let height = height.clamp(PANEL_MIN_HEIGHT, PANEL_MAX_HEIGHT).round();
    let current = window
        .inner_size()
        .ok()
        .map(|size| f64::from(size.height) / window.scale_factor().unwrap_or(1.0));
    if current.is_some_and(|current| (current - height).abs() < 1.0) {
        return;
    }
    let _ = window.set_size(LogicalSize::new(PANEL_WIDTH, height));
    if window.is_visible().unwrap_or(false) {
        place_panel(app, &window);
    }
}

// ---------------------------------------------------------------- orb

pub fn create_orb(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(ORB) {
        return Ok(window);
    }
    let window = builder(app, ORB)
        .inner_size(220.0, 96.0)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .build()?;
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Moved(position) = event {
            let shared = handle.state::<Shared>();
            lock(&shared.ui).orb_position = Some((f64::from(position.x), f64::from(position.y)));
        }
    });
    Ok(window)
}

fn place_orb(app: &AppHandle, window: &WebviewWindow) {
    let size = window
        .outer_size()
        .map(|size| (f64::from(size.width), f64::from(size.height)))
        .unwrap_or((220.0, 96.0));
    let saved = window_state::load(&app.state::<Shared>().data).orb;
    let works = work_areas(app);
    let origin = saved
        .filter(|position| placement::visible_on(*position, size, &works))
        .or_else(|| {
            let scale = window.scale_factor().unwrap_or(1.0);
            primary_work_area(app).map(|work| placement::corner_origin(size, work, 24.0 * scale))
        });
    if let Some((x, y)) = origin {
        let _ = window.set_position(PhysicalPosition::new(x as i32, y as i32));
        lock(&app.state::<Shared>().ui).orb_position = Some((x, y));
    }
}

pub fn set_orb_visible(app: &AppHandle, visible: bool) {
    if visible {
        let Ok(window) = create_orb(app) else { return };
        if !window.is_visible().unwrap_or(false) {
            place_orb(app, &window);
            let _ = window.show();
        }
    } else if let Some(window) = app.get_webview_window(ORB) {
        save_orb_position(app);
        let _ = window.hide();
    }
}

pub fn fit_orb(app: &AppHandle, width: f64, height: f64) {
    let Some(window) = app.get_webview_window(ORB) else {
        return;
    };
    let size = LogicalSize::new(
        width.clamp(40.0, 640.0).round(),
        height.clamp(40.0, 240.0).round(),
    );
    let _ = window.set_size(size);
    // Growing keeps the top-left corner; pull the orb back inside the work area it sits in.
    let (Ok(position), Ok(outer)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let (x, y) = (f64::from(position.x), f64::from(position.y));
    let Some(work) = work_areas(app).into_iter().find(|work| work.contains(x, y)) else {
        return;
    };
    let (clamped_x, clamped_y) = placement::keep_inside(
        (x, y),
        (f64::from(outer.width), f64::from(outer.height)),
        work,
    );
    if (clamped_x, clamped_y) != (x, y) {
        let _ = window.set_position(PhysicalPosition::new(clamped_x as i32, clamped_y as i32));
    }
}

pub fn orb_rect(app: &AppHandle) -> Option<Rect> {
    let window = app.get_webview_window(ORB)?;
    if !window.is_visible().unwrap_or(false) {
        return None;
    }
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    Some(Rect {
        x: f64::from(position.x),
        y: f64::from(position.y),
        width: f64::from(size.width),
        height: f64::from(size.height),
    })
}

/// Writes the orb position when it changed since the last write.
pub fn save_orb_position(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let position = {
        let mut ui = lock(&shared.ui);
        match ui.orb_position {
            Some(position) if ui.orb_saved_position != Some(position) => {
                ui.orb_saved_position = Some(position);
                position
            }
            _ => return,
        }
    };
    let _ = window_state::save(
        &shared.data,
        &window_state::WindowState {
            orb: Some(position),
        },
    );
}

// ---------------------------------------------------------------- settings

/// `false` when the window could not be created (the panel then stays where it was).
pub fn show_settings(app: &AppHandle, page: Option<&str>) -> bool {
    let window = match app.get_webview_window(SETTINGS) {
        Some(window) => {
            if let Some(page) = page {
                let _ = app.emit_to(SETTINGS, "agentcd://navigate", json!({ "page": page }));
            }
            window
        }
        None => {
            // A new window is not listening yet: it reads its first page from the address.
            let document = match page {
                Some(page) => format!("index.html?page={page}"),
                None => "index.html".to_string(),
            };
            let Ok(window) = builder_at(app, SETTINGS, &document)
                .inner_size(SETTINGS_SIZE.0, SETTINGS_SIZE.1)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                .shadow(true)
                .center()
                .build()
            else {
                crate::log_warn!("settings window could not be created");
                return false;
            };
            let handle = window.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = handle.hide();
                }
            });
            window
        }
    };
    hide_panel(app);
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    true
}

// ---------------------------------------------------------------- update

/// Top-left corner that centres `size` in `work`, never above or left of it.
fn centered(size: (f64, f64), work: Rect) -> (f64, f64) {
    (
        (work.x + ((work.width - size.0) / 2.0).max(0.0)).round(),
        (work.y + ((work.height - size.1) / 2.0).max(0.0)).round(),
    )
}

fn center_update(app: &AppHandle, window: &WebviewWindow) {
    let Some(monitor) = app.primary_monitor().ok().flatten() else {
        return;
    };
    let area = monitor.work_area();
    let work = Rect {
        x: f64::from(area.position.x),
        y: f64::from(area.position.y),
        width: f64::from(area.size.width),
        height: f64::from(area.size.height),
    };
    // Sized by the primary monitor's scale: the window may still sit on another monitor.
    let scale = monitor.scale_factor();
    let height = window
        .inner_size()
        .ok()
        .zip(window.scale_factor().ok())
        .map(|(size, own)| f64::from(size.height) / own)
        .unwrap_or(UPDATE_HEIGHT);
    let (x, y) = centered((UPDATE_WIDTH * scale, height * scale), work);
    let _ = window.set_position(PhysicalPosition::new(x as i32, y as i32));
}

/// Opens (or brings forward) the update window. `false` when it could not be created.
/// `focus` only when the user asked for it: a focus request from the background is refused by
/// Windows (the taskbar button flashes instead), and the WebView2 page then swallows the first
/// click on the window, so the automatic prompt shows without asking for focus.
pub fn show_update(app: &AppHandle, focus: bool) -> bool {
    let window = match app.get_webview_window(UPDATE) {
        Some(window) => window,
        None => {
            let Ok(window) = builder_at(app, UPDATE, "index.html?view=update")
                .inner_size(UPDATE_WIDTH, UPDATE_HEIGHT)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                .shadow(true)
                .skip_taskbar(false)
                .focused(focus)
                .build()
            else {
                crate::log_warn!("update window could not be created");
                return false;
            };
            center_update(app, &window);
            // Closing from the taskbar mid-download would hide the only cancel button.
            let handle = app.clone();
            window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let busy = handle
                        .try_state::<crate::app::updater::UpdateService>()
                        .is_some_and(|service| {
                            !crate::app::updater::may_close_window(service.snapshot().state)
                        });
                    if busy {
                        api.prevent_close();
                    }
                }
            });
            window
        }
    };
    hide_panel(app);
    let _ = window.unminimize();
    let _ = window.show();
    if focus {
        let _ = window.set_focus();
    }
    true
}

/// Fits the update window to its content and keeps its centre where it was.
pub fn fit_update(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window(UPDATE) else {
        return;
    };
    let height = height.clamp(UPDATE_MIN_HEIGHT, UPDATE_MAX_HEIGHT).round();
    let scale = window.scale_factor().unwrap_or(1.0);
    let (Ok(position), Ok(before)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    if (f64::from(before.height) / scale - height).abs() < 1.0 {
        return;
    }
    let center_y = f64::from(position.y) + f64::from(before.height) / 2.0;
    let _ = window.set_size(LogicalSize::new(UPDATE_WIDTH, height));
    let after = window
        .outer_size()
        .map(|size| (f64::from(size.width), f64::from(size.height)))
        .unwrap_or((UPDATE_WIDTH * scale, height * scale));
    let target = (f64::from(position.x), (center_y - after.1 / 2.0).round());
    let center_x = target.0 + after.0 / 2.0;
    let target = match work_area_at(app, center_x, center_y) {
        Some(work) => placement::keep_inside(target, after, work),
        None => target,
    };
    let _ = window.set_position(PhysicalPosition::new(target.0 as i32, target.1 as i32));
}

pub fn apply_theme(app: &AppHandle, appearance: Appearance) {
    for window in app.webview_windows().values() {
        let _ = window.set_theme(theme(appearance));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_window_centres_in_the_work_area() {
        let work = Rect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1032.0,
        };
        assert_eq!(centered((420.0, 240.0), work), (750.0, 396.0));
        let second = Rect {
            x: -2560.0,
            y: 40.0,
            width: 2560.0,
            height: 1400.0,
        };
        assert_eq!(centered((630.0, 360.0), second), (-1595.0, 560.0));
        assert_eq!(centered((3000.0, 240.0), work).0, 0.0);
    }
}
