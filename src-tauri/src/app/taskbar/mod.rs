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
    monitor::{AppState, Status},
    placement::Rect,
    settings::ResetStyle,
    tray::{self, source_remaining, tightest},
    tray_render::Tone,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The agent's name as everywhere else: `Codex`, `Claude`, `Antigravity`.
    pub name: String,
    /// `39%`, or `–` without data.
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

/// The readout for the current state: every enabled agent that has values (an agent that is not
/// installed or has nothing yet would only take room).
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
        if source.status != Status::Ok || source.windows.is_empty() {
            continue;
        }
        let remaining = source_remaining(source, now_ms);
        let window = tightest(source, now_ms);
        let reset = window
            .and_then(|window| window.resets_at_ms)
            .map(|at| i18n::reset_short(lang, style, at, now_ms))
            .unwrap_or_default();
        let tone = match remaining {
            None => Tone::Unknown,
            Some(0) => Tone::Empty,
            Some(value) if value <= threshold => Tone::Low,
            Some(_) => Tone::Normal,
        };
        spoken.push(i18n::tooltip_line(
            lang,
            source.id,
            remaining.map(|percent| (percent, (!reset.is_empty()).then(|| reset.clone()))),
        ));
        items.push(Item {
            name: i18n::source_name(source.id).to_string(),
            value: remaining.map_or_else(|| "–".to_string(), |value| format!("{value}%")),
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
            "AgentCD".to_string()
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
    use agentcd_core::{QuotaWindow, SourceId, WindowKind};

    fn source(id: SourceId, status: Status, used: Option<f64>) -> SourceState {
        SourceState {
            id,
            enabled: true,
            status,
            running: false,
            refreshing: false,
            plan: None,
            origin: None,
            observed_ms: Some(0),
            error: None,
            windows: used
                .map(|used| {
                    vec![QuotaWindow {
                        kind: WindowKind::SevenDay,
                        name: None,
                        minutes: Some(10080),
                        used_percent: used,
                        resets_at_ms: Some(10_000_000),
                    }]
                })
                .unwrap_or_default(),
        }
    }

    #[test]
    fn items_follow_the_sources_that_have_values() {
        let state = AppState {
            sources: vec![
                source(SourceId::Codex, Status::Ok, Some(61.0)),
                source(SourceId::Claude, Status::NotInstalled, None),
                source(SourceId::Antigravity, Status::Ok, Some(90.0)),
            ],
            updated_ms: 0,
        };
        let model = model(&state, true, 20, Lang::ZhCn, ResetStyle::Weekday, 0);
        let names: Vec<_> = model.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["Codex", "Antigravity"]);
        assert_eq!(model.items[0].value, "39%");
        assert_eq!(model.items[0].tone, Tone::Normal);
        assert_eq!(model.items[1].tone, Tone::Low);
        assert!(model.accessible.starts_with("AgentCD: Codex"));
    }

    #[test]
    fn a_used_up_window_reads_zero_and_empty() {
        let state = AppState {
            sources: vec![source(SourceId::Codex, Status::Ok, Some(100.0))],
            updated_ms: 0,
        };
        let model = model(&state, true, 20, Lang::En, ResetStyle::Weekday, 0);
        assert_eq!(model.items[0].value, "0%");
        assert_eq!(model.items[0].tone, Tone::Empty);
    }
}
