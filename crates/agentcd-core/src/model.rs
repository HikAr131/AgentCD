use serde::{Deserialize, Serialize};

/// The three agents AgentCD watches, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceId {
    Codex,
    Claude,
    Antigravity,
}

impl SourceId {
    pub const ALL: [SourceId; 3] = [SourceId::Codex, SourceId::Claude, SourceId::Antigravity];

    pub fn key(self) -> &'static str {
        match self {
            SourceId::Codex => "codex",
            SourceId::Claude => "claude",
            SourceId::Antigravity => "antigravity",
        }
    }

    pub fn from_key(key: &str) -> Option<SourceId> {
        SourceId::ALL.into_iter().find(|id| id.key() == key)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowKind {
    FiveHour,
    SevenDay,
    ModelWeek,
    Other,
}

/// Where a snapshot was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    CodexRollout,
    ClaudeDesktopCache,
    ClaudeCodeCache,
    AgyReport,
    AgyServer,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub kind: WindowKind,
    /// Model or model-group name (`Fable`, `Gemini`, `Claude/GPT`); `None` for account-wide windows.
    pub name: Option<String>,
    pub minutes: Option<u32>,
    /// Percent of the window already used, 0..=100 validated by the reader.
    pub used_percent: f64,
    /// Epoch milliseconds; `None` when unknown or when the window has not started.
    pub resets_at_ms: Option<i64>,
    /// The reset was projected from an earlier one rather than read (Claude's weekly window
    /// when Desktop's history gives none, PLAN 4.1). Omitted from JSON when `false`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reset_estimated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub source: SourceId,
    pub origin: Origin,
    /// When the vendor computed these values (epoch milliseconds).
    pub observed_ms: i64,
    /// Raw plan identifier as the vendor wrote it (`prolite`, `claude_max`), if any.
    pub plan: Option<String>,
    /// Sorted by `sort_windows`.
    pub windows: Vec<QuotaWindow>,
}

fn kind_rank(kind: WindowKind) -> u8 {
    match kind {
        WindowKind::FiveHour => 0,
        WindowKind::Other => 1,
        WindowKind::SevenDay => 2,
        WindowKind::ModelWeek => 3,
    }
}

/// Unnamed windows first by length (shortest first), then named groups in first-seen order,
/// each group by length. Windows with unknown length go last within their group.
pub fn sort_windows(windows: &mut [QuotaWindow]) {
    let mut group_order: Vec<String> = Vec::new();
    for window in windows.iter() {
        if let Some(name) = &window.name {
            if !group_order.contains(name) {
                group_order.push(name.clone());
            }
        }
    }
    windows.sort_by_key(|window| {
        let group = match &window.name {
            None => 0,
            Some(name) => {
                1 + group_order
                    .iter()
                    .position(|n| n == name)
                    .unwrap_or(usize::MAX - 1)
            }
        };
        let minutes = window.minutes.map(u64::from).unwrap_or(u64::MAX);
        (group, minutes, kind_rank(window.kind))
    });
}

/// Reject malformed readings rather than promoting them to empty or full.
pub(crate) fn clamp_percent(value: f64) -> Option<f64> {
    (0.0..=100.0).contains(&value).then_some(value)
}

impl WindowKind {
    /// The kind of an account-wide window of this length: 290–310 minutes is the 5-hour window,
    /// 10000–10160 the weekly one, anything else `Other`.
    pub fn for_minutes(minutes: u32) -> WindowKind {
        match minutes {
            290..=310 => WindowKind::FiveHour,
            10_000..=10_160 => WindowKind::SevenDay,
            _ => WindowKind::Other,
        }
    }

    /// The canonical length of the kind (300 / 10080), or `minutes` for `Other`.
    pub fn canonical_minutes(self, minutes: u32) -> u32 {
        match self {
            WindowKind::FiveHour => 300,
            WindowKind::SevenDay | WindowKind::ModelWeek => 10_080,
            WindowKind::Other => minutes,
        }
    }
}

impl QuotaWindow {
    pub fn is_current(&self, now_ms: i64) -> bool {
        !self.has_reset(now_ms) && clamp_percent(self.used_percent).is_some()
    }

    /// The share still available, 0..=100.
    pub fn remaining_percent(&self) -> f64 {
        (100.0 - self.used_percent).clamp(0.0, 100.0)
    }

    /// `true` once `now_ms` has reached the reset time: the window has started over.
    pub fn has_reset(&self, now_ms: i64) -> bool {
        self.resets_at_ms.is_some_and(|at| now_ms >= at)
    }
}

impl Snapshot {
    pub(crate) fn new(
        source: SourceId,
        origin: Origin,
        observed_ms: i64,
        plan: Option<String>,
        mut windows: Vec<QuotaWindow>,
    ) -> Snapshot {
        sort_windows(&mut windows);
        Snapshot {
            source,
            origin,
            observed_ms,
            plan,
            windows,
        }
    }
}
