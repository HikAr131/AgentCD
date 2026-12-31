//! The tray / menu bar item: a ring for the tightest quota, a three-line tooltip and a menu.
use crate::app::{
    i18n::{self, Lang},
    monitor::{AppState, SourceState},
    notify::remaining_percent,
    placement::Rect,
    state::Shared,
    tray_render::{self, RingSpec, Tone},
    windows,
};
use agentcd_core::QuotaWindow;
use std::sync::atomic::{AtomicI64, Ordering};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};

const TRAY_ID: &str = "agentcd";
static NEXT_EXPIRY: AtomicI64 = AtomicI64::new(i64::MAX);

fn next_expiry(state: &AppState, now: i64) -> i64 {
    state
        .sources
        .iter()
        .filter(|source| source.is_fresh(now))
        .flat_map(|source| {
            source
                .windows
                .iter()
                .filter(|window| window.is_current(now))
                .filter_map(|window| window.resets_at_ms)
                .chain(
                    source
                        .observed_ms
                        .map(|at| at.saturating_add(agentcd_core::analytics::STALE_MS + 1)),
                )
        })
        .min()
        .unwrap_or(i64::MAX)
}

pub fn expired(_app: &AppHandle) -> bool {
    chrono::Utc::now().timestamp_millis() >= NEXT_EXPIRY.load(Ordering::Relaxed)
}

/// The window that runs out first among those that have not reset yet.
pub fn tightest(source: &SourceState, now_ms: i64) -> Option<&QuotaWindow> {
    if !source.is_fresh(now_ms) {
        return None;
    }
    tightest_window(&source.windows, now_ms)
}

pub(super) fn tightest_window<'a>(
    windows: impl IntoIterator<Item = &'a QuotaWindow>,
    now_ms: i64,
) -> Option<&'a QuotaWindow> {
    windows
        .into_iter()
        .filter(|window| window.is_current(now_ms))
        .min_by(|a, b| {
            b.used_percent
                .partial_cmp(&a.used_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.resets_at_ms.cmp(&a.resets_at_ms))
        })
}

/// A scheduled reset alone never establishes a fresh reading.
pub fn source_remaining(source: &SourceState, now_ms: i64) -> Option<u32> {
    tightest(source, now_ms).map(remaining_percent)
}

pub(super) fn tone(remaining: Option<u32>, threshold: u32) -> Tone {
    match remaining {
        None => Tone::Unknown,
        Some(0) => Tone::Empty,
        Some(value) if value <= threshold => Tone::Low,
        Some(_) => Tone::Normal,
    }
}

#[cfg(windows)]
pub fn dark_taskbar() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|key| key.get_value::<u32, _>("SystemUsesLightTheme"))
        .map(|light| light == 0)
        .unwrap_or(true)
}

#[cfg(not(windows))]
pub fn dark_taskbar() -> bool {
    false
}

fn icon_size(app: &AppHandle) -> u32 {
    if cfg!(target_os = "macos") {
        return 44;
    }
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|monitor| monitor.scale_factor())
        .unwrap_or(1.0);
    ((16.0 * scale).round() as u32).clamp(16, 64)
}

fn build_menu(app: &AppHandle, lang: Lang, orb_visible: bool) -> tauri::Result<Menu<tauri::Wry>> {
    let text = i18n::menu(lang);
    let open = MenuItem::with_id(app, "open", text.open_panel, true, None::<&str>)?;
    let share = super::share::menu::build(app, lang)?;
    let orb = MenuItem::with_id(
        app,
        "orb",
        if orb_visible {
            text.hide_orb
        } else {
            text.show_orb
        },
        true,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, "settings", text.settings, true, None::<&str>)?;
    let overview = MenuItem::with_id(app, "overview", text.overview, true, None::<&str>)?;
    let history = MenuItem::with_id(app, "history", text.history, true, None::<&str>)?;
    let habits = MenuItem::with_id(app, "habits", text.habits, true, None::<&str>)?;
    let notifications =
        MenuItem::with_id(app, "notifications", text.notifications, true, None::<&str>)?;
    let group = PredefinedMenuItem::separator(app)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", text.quit, true, None::<&str>)?;
    if app.state::<Shared>().settings().edge_auto_hide {
        let expand = MenuItem::with_id(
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
                &expand,
                &group,
                &overview,
                &history,
                &habits,
                &notifications,
                &settings,
                &separator,
                &quit,
            ],
        )
    } else {
        Menu::with_items(
            app,
            &[
                &open,
                &share,
                &orb,
                &group,
                &overview,
                &history,
                &habits,
                &notifications,
                &settings,
                &separator,
                &quit,
            ],
        )
    }
}

pub fn attach(app: &AppHandle) -> tauri::Result<()> {
    let shared = app.state::<Shared>();
    let settings = shared.settings();
    let lang = i18n::resolve(settings.language);
    let menu = build_menu(app, lang, settings.orb_visible)?;
    let size = icon_size(app);
    let (arc, track, core) =
        tray_render::palette(Tone::Unknown, dark_taskbar(), cfg!(target_os = "macos"));
    let pixels = tray_render::render(
        size,
        &RingSpec {
            fraction: None,
            arc,
            track,
            core,
        },
    );
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(Image::new_owned(pixels, size, size))
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("AgentCD")
        .menu(&menu)
        .show_menu_on_left_click(false)
        // Menu clicks are handled once, by the app-wide handler in `lib.rs`.
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                let app = tray.app_handle();
                let scale = app
                    .primary_monitor()
                    .ok()
                    .flatten()
                    .map(|monitor| monitor.scale_factor())
                    .unwrap_or(1.0);
                let position = rect.position.to_physical::<f64>(scale);
                let size = rect.size.to_physical::<f64>(scale);
                windows::toggle_panel_from_tray(
                    app,
                    Rect {
                        x: position.x,
                        y: position.y,
                        width: size.width,
                        height: size.height,
                    },
                );
            }
        })
        .build(app)?;
    Ok(())
}

fn tray(app: &AppHandle) -> Option<TrayIcon> {
    app.tray_by_id(TRAY_ID)
}

/// Takes the icon out of the notification area for good (before an update hands over).
pub fn detach(app: &AppHandle) {
    if let Some(tray) = app.remove_tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(false);
    }
}

pub fn refresh_menu(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let settings = shared.settings();
    if let (Some(tray), Ok(menu)) = (
        tray(app),
        build_menu(app, i18n::resolve(settings.language), settings.orb_visible),
    ) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn update(app: &AppHandle, state: &AppState) {
    let Some(tray) = tray(app) else { return };
    let shared = app.state::<Shared>();
    let settings = shared.settings();
    let lang = i18n::resolve(settings.language);
    let now = chrono::Utc::now().timestamp_millis();
    NEXT_EXPIRY.store(next_expiry(state, now), Ordering::Relaxed);
    let enabled: Vec<&SourceState> = state
        .sources
        .iter()
        .filter(|source| source.enabled)
        .collect();
    let lowest = enabled
        .iter()
        .filter_map(|source| source_remaining(source, now))
        .min();
    let tone = tone(lowest, u32::from(settings.low_threshold));
    let size = icon_size(app);
    let (arc, track, core) = tray_render::palette(tone, dark_taskbar(), cfg!(target_os = "macos"));
    let fraction = lowest.map(|value| f64::from(value) / 100.0);
    let pixels = tray_render::render(
        size,
        &RingSpec {
            fraction,
            arc,
            track,
            core,
        },
    );
    let _ = tray.set_icon(Some(Image::new_owned(pixels, size, size)));
    #[cfg(target_os = "macos")]
    {
        let _ = tray.set_icon_as_template(true);
        let _ = tray.set_title(Some(
            lowest.map_or_else(|| "—".to_owned(), |value| format!("{value}%")),
        ));
    }
    let mut lines = vec!["AgentCD".to_string()];
    for source in enabled {
        let remaining = tightest(source, now).map(|window| {
            let reset = window
                .resets_at_ms
                .map(|at| i18n::reset_short(lang, settings.reset_style, at, now));
            (remaining_percent(window), reset)
        });
        lines.push(i18n::tooltip_line(lang, source.id, remaining));
    }
    let mut tooltip = lines.join("\n");
    if tooltip.encode_utf16().count() > 120 {
        tooltip = tooltip.chars().take(100).collect();
    }
    let _ = tray.set_tooltip(Some(tooltip));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::monitor::Status;
    use agentcd_core::{SourceId, WindowKind};

    fn state(windows: Vec<QuotaWindow>) -> SourceState {
        SourceState {
            id: SourceId::Antigravity,
            enabled: true,
            status: Status::Ok,
            running: false,
            refreshing: false,
            plan: None,
            origin: None,
            observed_ms: Some(1),
            error: None,
            windows,
        }
    }

    fn window(used: f64, resets_at_ms: Option<i64>) -> QuotaWindow {
        QuotaWindow {
            kind: WindowKind::FiveHour,
            name: None,
            minutes: Some(300),
            used_percent: used,
            resets_at_ms,
            reset_estimated: false,
        }
    }

    #[test]
    fn tightest_ignores_windows_that_already_reset() {
        let source = state(vec![
            window(90.0, Some(10)),
            window(40.0, Some(1000)),
            window(10.0, None),
        ]);
        assert_eq!(source_remaining(&source, 100), Some(60));
        assert_eq!(source_remaining(&source, 5), Some(10));
    }

    #[test]
    fn reset_without_new_observation_is_unknown() {
        let source = state(vec![window(90.0, Some(10))]);
        assert_eq!(source_remaining(&source, 10), None);
        assert_eq!(source_remaining(&source, 100), None);
    }

    #[test]
    fn later_reset_wins_ties_before_input_order() {
        let source = state(vec![
            window(50.0, None),
            window(50.0, Some(110)),
            window(50.0, Some(120)),
            window(50.0, Some(120)),
        ]);
        assert!(std::ptr::eq(
            tightest(&source, 100).unwrap(),
            &source.windows[2]
        ));
    }

    #[test]
    fn unusable_readings_do_not_compete() {
        let mut source = state(vec![
            window(f64::NAN, None),
            window(110.0, None),
            window(-1.0, None),
            window(60.0, None),
        ]);
        assert_eq!(source_remaining(&source, 0), None);
        assert_eq!(source_remaining(&source, 1), Some(40));
        assert_eq!(source_remaining(&source, 3_600_002), None);
        source.enabled = false;
        assert_eq!(source_remaining(&source, 1), None);
    }

    #[test]
    fn deadlines_include_observation_age_and_reset() {
        let state = AppState {
            sources: vec![state(vec![window(62., Some(200)), window(50., None)])],
            updated_ms: 1,
        };
        assert_eq!(next_expiry(&state, 1), 200);
        assert_eq!(next_expiry(&state, 200), 3_600_002);
        assert_eq!(next_expiry(&state, 3_600_002), i64::MAX);
    }

    #[test]
    fn tones() {
        assert_eq!(tone(None, 20), Tone::Unknown);
        assert_eq!(tone(Some(0), 20), Tone::Empty);
        assert_eq!(tone(Some(20), 20), Tone::Low);
        assert_eq!(tone(Some(21), 20), Tone::Normal);
    }
}
