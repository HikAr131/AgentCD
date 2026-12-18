//! Statistics on projected quota readings. No device clock, storage or client identifiers.
mod forecast;
#[cfg(test)]
mod tests;
mod timeline;

use crate::{time::plausible_ms, QuotaWindow, SourceId, WindowKind};
pub use forecast::{forecast, Forecast, ForecastStatus, HabitHour, HabitHourReason, Habits};
use serde::{Deserialize, Serialize};
pub use timeline::{calendar_start, days, trend, DayReason, HistoryDay, Timeline, TrendPoint};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
pub const MAX_GAP_MS: i64 = 30 * MINUTE;
pub const STALE_MS: i64 = HOUR;

pub fn known_model(source: SourceId, name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("");
    }
    let names: &[&'static str] = match source {
        SourceId::Codex => &[],
        SourceId::Claude => &["Fable", "Opus", "Sonnet"],
        SourceId::Antigravity => &["Gemini", "Gemini Argon", "Claude/GPT"],
    };
    names.iter().copied().find(|n| name.eq_ignore_ascii_case(n))
}

pub fn model_key(source: SourceId, window: &QuotaWindow) -> Option<&'static str> {
    match window.name.as_deref() {
        None => Some(""),
        Some("") => None,
        Some(name) => known_model(source, name),
    }
}

pub fn valid_minutes(kind: WindowKind, minutes: u32) -> bool {
    minutes == 0
        || match kind {
            WindowKind::ModelWeek => WindowKind::for_minutes(minutes) == WindowKind::SevenDay,
            _ => WindowKind::for_minutes(minutes) == kind,
        }
}

fn valid_reset(observed: i64, reset: i64, minutes: u32) -> bool {
    plausible_ms(observed)
        && plausible_ms(reset)
        && observed < reset
        && reset - observed <= i64::from(minutes) * MINUTE
}

pub fn confirmed_reset(window: &QuotaWindow, observed_ms: i64) -> Option<i64> {
    let minutes = window.minutes?;
    let reset = window.resets_at_ms?;
    (valid_minutes(window.kind, minutes) && valid_reset(observed_ms, reset, minutes))
        .then_some(reset)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodChange {
    Same,
    New,
    Unknown,
}

pub fn period_change(
    anchor: i64,
    reset: i64,
    observed_ms: i64,
    next_reset: i64,
    minutes: u32,
) -> PeriodChange {
    if !valid_reset(observed_ms, next_reset, minutes)
        || !plausible_ms(reset)
        || !plausible_ms(anchor)
    {
        return PeriodChange::Unknown;
    }
    if observed_ms < reset && next_reset.abs_diff(anchor) <= MINUTE as u64 {
        PeriodChange::Same
    } else if observed_ms >= reset && next_reset - i64::from(minutes) * MINUTE >= reset - MINUTE {
        PeriodChange::New
    } else {
        PeriodChange::Unknown
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeriesKey {
    pub source: SourceId,
    pub model_key: String,
    pub kind: WindowKind,
    pub minutes: u32,
}

impl SeriesKey {
    pub fn for_window(source: SourceId, window: &QuotaWindow) -> Option<Self> {
        let key = Self {
            source,
            model_key: model_key(source, window)?.to_owned(),
            kind: window.kind,
            minutes: window.minutes.unwrap_or_default(),
        };
        key.valid().then_some(key)
    }

    pub fn valid(&self) -> bool {
        if known_model(self.source, &self.model_key) != Some(self.model_key.as_str())
            || !valid_minutes(self.kind, self.minutes)
        {
            return false;
        }
        match self.source {
            SourceId::Codex => self.kind != WindowKind::ModelWeek,
            SourceId::Claude => match self.kind {
                WindowKind::ModelWeek => !self.model_key.is_empty(),
                WindowKind::FiveHour | WindowKind::SevenDay => self.model_key.is_empty(),
                WindowKind::Other => false,
            },
            SourceId::Antigravity => {
                !self.model_key.is_empty() && self.kind != WindowKind::ModelWeek
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Sample {
    pub observed_ms: i64,
    pub used_percent: f64,
    pub resets_at_ms: Option<i64>,
    pub break_before: bool,
    pub rebase: bool,
}

impl Sample {
    pub fn confirmed_reset(&self, minutes: u32) -> Option<i64> {
        self.resets_at_ms
            .filter(|&r| valid_reset(self.observed_ms, r, minutes))
    }

    pub fn valid(&self) -> bool {
        plausible_ms(self.observed_ms)
            && (0.0..=100.0).contains(&self.used_percent)
            && self
                .resets_at_ms
                .is_none_or(|t| plausible_ms(t) && t > self.observed_ms)
    }

    pub fn from_window(window: &QuotaWindow, observed_ms: i64, now_ms: i64) -> Option<Self> {
        let sample = Sample {
            observed_ms,
            used_percent: window.used_percent,
            resets_at_ms: window.resets_at_ms,
            break_before: false,
            rebase: false,
        };
        (sample.valid()
            && observed_ms <= now_ms
            && now_ms - observed_ms <= STALE_MS
            && !window.has_reset(now_ms))
        .then_some(sample)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    Disabled,
    Unavailable,
    Stale,
    Waiting,
    Invalid,
    UnknownModel,
    UnknownPeriod,
    MissingReset,
    JustStarted,
    HistoryOff,
    Storage,
    Insufficient,
    Interrupted,
    NeedsUpdate,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Insight {
    pub index: usize,
    pub key: Option<SeriesKey>,
    pub observed_ms: Option<i64>,
    pub resets_at_ms: Option<i64>,
    pub used_percent: Option<f64>,
    pub even_percent: Option<f64>,
    pub ratio: Option<f64>,
    pub allowance: Option<f64>,
    pub per_day: bool,
    pub reason: Option<Reason>,
    pub forecast: Forecast,
}

impl Insight {
    pub fn current(
        source: SourceId,
        index: usize,
        window: &QuotaWindow,
        observed_ms: Option<i64>,
        now_ms: i64,
        unavailable: Option<Reason>,
    ) -> Self {
        let key = SeriesKey::for_window(source, window);
        let mut item = Self {
            index,
            key,
            observed_ms,
            resets_at_ms: window.resets_at_ms,
            used_percent: None,
            even_percent: None,
            ratio: None,
            allowance: None,
            per_day: false,
            reason: None,
            forecast: Forecast::unknown(Reason::Insufficient),
        };
        item.reason = item.evaluate(source, window, now_ms, unavailable);
        if let Some(reason) = item.reason {
            item.forecast = Forecast::unknown(reason);
        }
        if item.used_percent == Some(100.0) {
            item.forecast.status = ForecastStatus::Depleted;
            item.forecast.reason = None;
        }
        item
    }

    fn evaluate(
        &mut self,
        source: SourceId,
        window: &QuotaWindow,
        now: i64,
        unavailable: Option<Reason>,
    ) -> Option<Reason> {
        if unavailable.is_some() {
            return unavailable;
        }
        let Some(t) = self.observed_ms else {
            return Some(Reason::Unavailable);
        };
        if !plausible_ms(t)
            || t > now
            || !(0.0..=100.0).contains(&window.used_percent)
            || self
                .resets_at_ms
                .is_some_and(|r| !plausible_ms(r) || r <= t)
        {
            return Some(Reason::Invalid);
        }
        if window.has_reset(now) {
            return Some(Reason::Waiting);
        }
        if now - t > STALE_MS {
            return Some(Reason::Stale);
        }
        self.used_percent = Some(window.used_percent);
        if model_key(source, window).is_none() {
            return Some(Reason::UnknownModel);
        }
        let minutes = window.minutes.unwrap_or_default();
        if self.key.is_none() || minutes == 0 {
            return Some(Reason::UnknownPeriod);
        }
        if self.resets_at_ms.is_none() {
            return Some(Reason::MissingReset);
        }
        let Some(reset) = confirmed_reset(window, t) else {
            return Some(Reason::Invalid);
        };
        let left = reset - t;
        let duration = i64::from(minutes) * MINUTE;
        let passed = duration - left;
        let even = 100.0 * passed as f64 / duration as f64;
        self.even_percent = Some(even);
        self.per_day = left >= DAY;
        self.allowance = Some(window.remaining_percent() * left.min(DAY) as f64 / left as f64);
        if even < 1.0 || passed < 5 * MINUTE {
            return Some(Reason::JustStarted);
        }
        self.ratio = Some(window.used_percent / even);
        None
    }
}
