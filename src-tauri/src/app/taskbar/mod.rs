//! The Windows taskbar readout: one item per agent (quota ring, remaining percent, name and
//! reset time) drawn into a small window that lives inside the taskbar, just before the
//! notification area. Modelled on agent-speed's taskbar widget (zoefix/agent-speed, MIT,
//! `windows/src/AgentSpeed/Taskbar`). macOS has no taskbar: the menu bar item stands in for it.
mod layout;
#[cfg(windows)]
mod render;
#[cfg(windows)]
mod win;

pub use layout::widget_rect;

use crate::app::{
    i18n::{self, Lang},
    monitor::AppState,
    notify::remaining_percent,
    placement::Rect,
    settings::ResetStyle,
    tray::{self, tightest_window},
    tray_render::Tone,
};
use agentcd_core::{QuotaWindow, SourceId};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The agent's name as everywhere else: `Codex`, `Claude`, `Antigravity`.
    pub name: String,
    /// `39%`, or `—` without data.
    pub value: String,
    /// Short reset time (`42m`, `3h`, `周五`), empty when unknown.
    pub reset: String,
    /// Remaining share 0..=1 for the ring.
    pub fraction: Option<f64>,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Model {
    pub enabled: bool,
    pub items: Vec<Item>,
    /// The taskbar uses the dark theme (light text).
    pub dark: bool,
    /// What a screen reader announces.
    pub accessible: String,
}

/// What the widget reports back. Rectangles are in physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    Clicked(Rect),
    Menu,
    /// The taskbar switched between light and dark: the tray icon and the readout recolour.
    ThemeChanged,
}

fn is_gemini(window: &QuotaWindow) -> bool {
    window
        .name
        .as_deref()
        .and_then(|name| name.split_whitespace().next())
        .is_some_and(|model| model.eq_ignore_ascii_case("Gemini"))
}

/// The readout for the current state: every enabled agent that has values (an agent that is not
/// installed or has nothing yet would only take room). Antigravity summarizes its Gemini quota.
pub fn model(
    state: &AppState,
    enabled: bool,
    threshold: u32,
    lang: Lang,
    style: ResetStyle,
    now_ms: i64,
) -> Model {
    let mut items = Vec::new();
    let mut spoken = Vec::new();
    for source in state.sources.iter().filter(|source| source.enabled) {
        let mut windows = source
            .windows
            .iter()
            .filter(|window| source.id != SourceId::Antigravity || is_gemini(window))
            .peekable();
        if windows.peek().is_none() {
            continue;
        }
        let window = if source.is_fresh(now_ms) {
            tightest_window(windows, now_ms)
        } else {
            None
        };
        let remaining = window.map(remaining_percent);
        let reset = window
            .and_then(|window| window.resets_at_ms)
            .map(|at| i18n::reset_short(lang, style, at, now_ms))
            .unwrap_or_default();
        let tone = tray::tone(remaining, threshold);
        spoken.push(i18n::tooltip_line(
            lang,
            source.id,
            remaining.map(|value| (value, (!reset.is_empty()).then(|| reset.clone()))),
        ));
        items.push(Item {
            name: i18n::source_name(source.id).to_string(),
            value: remaining.map_or_else(|| "—".to_string(), |value| format!("{value}%")),
            reset,
            fraction: remaining.map(|value| f64::from(value) / 100.0),
            tone,
        });
    }
    Model {
        enabled,
        items,
        dark: tray::dark_taskbar(),
        accessible: if spoken.is_empty() {
            "AgentCD —".to_string()
        } else {
            format!("AgentCD: {}", spoken.join("; "))
        },
    }
}

/// Rebuilds the readout from the monitor's state and the settings. Callers on different threads
/// take turns, so a model built from older settings never lands after a newer one.
pub fn refresh(app: &tauri::AppHandle) {
    use tauri::Manager;
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Some(taskbar) = app.try_state::<Taskbar>() else {
        return;
    };
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let shared = app.state::<crate::app::state::Shared>();
    let settings = shared.settings();
    let now = chrono::Utc::now().timestamp_millis();
    taskbar.update(model(
        &shared.monitor.snapshot(),
        settings.taskbar_visible,
        u32::from(settings.low_threshold),
        i18n::resolve(settings.language),
        settings.reset_style,
        now,
    ));
}

/// The running widget. Without a Windows taskbar every call does nothing.
pub struct Taskbar {
    #[cfg(windows)]
    inner: win::Host,
}

impl Taskbar {
    pub fn start(on_event: impl Fn(Event) + Send + Sync + 'static) -> Taskbar {
        #[cfg(windows)]
        {
            Taskbar {
                inner: win::Host::start(Box::new(on_event)),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = on_event;
            Taskbar {}
        }
    }

    pub fn update(&self, model: Model) {
        #[cfg(windows)]
        self.inner.update(model);
        #[cfg(not(windows))]
        let _ = model;
    }

    /// The widget's current rectangle on screen, when it is shown.
    pub fn rect(&self) -> Option<Rect> {
        #[cfg(windows)]
        {
            self.inner.rect()
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn stop(&self) {
        #[cfg(windows)]
        self.inner.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::monitor::SourceState;
    use crate::app::monitor::Status;
    use agentcd_core::WindowKind;

    fn source(id: SourceId, status: Status, used: Option<f64>) -> SourceState {
        SourceState {
            id,
            enabled: true,
            status,
            running: false,
            refreshing: false,
            plan: None,
            origin: None,
            observed_ms: Some(1),
            error: None,
            windows: used
                .map(|used| {
                    vec![QuotaWindow {
                        kind: WindowKind::SevenDay,
                        name: None,
                        minutes: Some(10080),
                        used_percent: used,
                        resets_at_ms: Some(10_000_000),
                        reset_estimated: false,
                    }]
                })
                .unwrap_or_default(),
        }
    }

    #[test]
    fn items_follow_the_sources_that_have_values() {
        let mut antigravity = source(SourceId::Antigravity, Status::Ok, Some(90.0));
        antigravity.windows[0].name = Some("Gemini Argon".into());
        let state = AppState {
            sources: vec![
                source(SourceId::Codex, Status::Ok, Some(61.0)),
                source(SourceId::Claude, Status::NotInstalled, None),
                antigravity,
            ],
            updated_ms: 0,
        };
        let model = model(&state, true, 20, Lang::ZhCn, ResetStyle::Weekday, 1);
        let names: Vec<_> = model.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["Codex", "Antigravity"]);
        assert_eq!(model.items[0].value, "39%");
        assert_eq!(model.items[0].tone, Tone::Normal);
        assert_eq!(model.items[1].tone, Tone::Low);
        assert!(model.accessible.starts_with("AgentCD: Codex"));
    }

    #[test]
    fn antigravity_uses_gemini_for_both_remaining_and_reset() {
        let mut antigravity = source(SourceId::Antigravity, Status::Ok, Some(81.6));
        antigravity.windows[0].name = Some("Claude/GPT".into());
        antigravity.windows[0].resets_at_ms = Some(36_000_000);
        antigravity.windows.extend([
            QuotaWindow {
                kind: WindowKind::FiveHour,
                name: Some("Gemini".into()),
                minutes: Some(300),
                used_percent: 21.51,
                resets_at_ms: Some(7_200_001),
                reset_estimated: false,
            },
            QuotaWindow {
                kind: WindowKind::SevenDay,
                name: Some("Gemini".into()),
                minutes: Some(10_080),
                used_percent: 19.3,
                resets_at_ms: Some(25_200_001),
                reset_estimated: false,
            },
        ]);
        let mut state = AppState {
            sources: vec![antigravity],
            updated_ms: 0,
        };

        let before = model(&state, true, 20, Lang::En, ResetStyle::Weekday, 1);
        assert_eq!(before.items[0].value, "78%");
        assert_eq!(before.items[0].reset, "2h");
        assert_eq!(before.items[0].tone, Tone::Normal);

        let stale = model(&state, true, 20, Lang::En, ResetStyle::Weekday, 7_200_000);
        assert_eq!(stale.items[0].value, "—");
        assert!(stale.items[0].reset.is_empty());
        state.sources[0].observed_ms = Some(7_200_001);
        let after = model(&state, true, 20, Lang::En, ResetStyle::Weekday, 7_200_001);
        assert_eq!(after.items[0].value, "81%");
        assert_eq!(after.items[0].reset, "5h");

        state.sources[0].observed_ms = Some(25_199_999);
        let reset = model(&state, true, 20, Lang::En, ResetStyle::Weekday, 25_200_001);
        assert_eq!(reset.items[0].value, "—");
        assert_eq!(reset.items[0].tone, Tone::Unknown);
        assert_eq!(reset.items[0].fraction, None);
        assert!(reset.items[0].reset.is_empty());
    }

    #[test]
    fn antigravity_without_gemini_does_not_show_another_models_quota() {
        let mut antigravity = source(SourceId::Antigravity, Status::Ok, Some(81.6));
        antigravity.windows[0].name = Some("Claude/GPT".into());
        let state = AppState {
            sources: vec![antigravity],
            updated_ms: 0,
        };
        assert!(model(&state, true, 20, Lang::En, ResetStyle::Weekday, 1)
            .items
            .is_empty());
    }

    #[test]
    fn a_used_up_window_reads_zero_and_empty() {
        let state = AppState {
            sources: vec![source(SourceId::Codex, Status::Ok, Some(100.0))],
            updated_ms: 0,
        };
        let model = model(&state, true, 20, Lang::En, ResetStyle::Weekday, 1);
        assert_eq!(model.items[0].value, "0%");
        assert_eq!(model.items[0].tone, Tone::Empty);
    }
}
