use super::*;
use chrono::{NaiveDate, TimeZone, Timelike};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ForecastStatus {
    Depleted,
    BeforeReset,
    UntilReset,
    Unknown,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Forecast {
    pub status: ForecastStatus,
    pub reason: Option<Reason>,
    pub samples: usize,
    pub span_ms: i64,
    pub rate_per_hour: Option<f64>,
    pub exhausted_ms: Option<i64>,
    pub adjusted: bool,
}

impl Forecast {
    pub(super) fn unknown(reason: Reason) -> Self {
        Self {
            status: ForecastStatus::Unknown,
            reason: Some(reason),
            samples: 0,
            span_ms: 0,
            rate_per_hour: None,
            exhausted_ms: None,
            adjusted: false,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Habits {
    pub days: usize,
    pub hours: Vec<HabitHour>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HabitHourReason {
    InsufficientDays,
    InsufficientCoverage,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HabitHour {
    pub hour: usize,
    pub days: usize,
    pub covered_ms: i64,
    pub rate_per_hour: Option<f64>,
    pub reason: Option<HabitHourReason>,
}

#[derive(Default)]
struct Hour {
    dates: HashMap<NaiveDate, i64>,
    covered_ms: i64,
    delta: f64,
}

impl Habits {
    pub fn new<T: TimeZone>(timeline: &Timeline, tz: &T, through_ms: i64) -> Self {
        let mut dates = HashSet::new();
        let mut hours: [Hour; 24] = std::array::from_fn(|_| Hour::default());
        for pair in timeline.readings.windows(2) {
            let start = pair[0].sample.observed_ms;
            let end = pair[1].sample.observed_ms;
            if end > through_ms {
                break;
            }
            let Some(delta) = pair[1].delta.filter(|_| !pair[1].recovering) else {
                continue;
            };
            let Some(a) = tz.timestamp_millis_opt(start).single() else {
                continue;
            };
            let Some(b) = tz.timestamp_millis_opt(end - 1).single() else {
                continue;
            };
            if a.hour() != b.hour() || a.date_naive() != b.date_naive() {
                continue;
            }
            dates.insert(a.date_naive());
            let h = &mut hours[a.hour() as usize];
            *h.dates.entry(a.date_naive()).or_default() += end - start;
            h.covered_ms += end - start;
            h.delta += delta;
        }
        let days = dates.len();
        let hours = hours
            .into_iter()
            .enumerate()
            .map(|(hour, h)| {
                let count = h.dates.values().filter(|v| **v >= 30 * MINUTE).count();
                let reason = if days < 7 {
                    Some(HabitHourReason::InsufficientDays)
                } else if count < 3 {
                    Some(HabitHourReason::InsufficientCoverage)
                } else {
                    None
                };
                let rate_per_hour = reason
                    .is_none()
                    .then(|| h.delta * HOUR as f64 / h.covered_ms as f64);
                HabitHour {
                    hour,
                    days: count,
                    covered_ms: h.covered_ms,
                    rate_per_hour,
                    reason,
                }
            })
            .collect();
        Self { days, hours }
    }

    fn weights(&self) -> Option<[Option<f64>; 24]> {
        let mut delta = 0.0;
        let mut span = 0;
        for h in &self.hours {
            if let Some(rate) = h.rate_per_hour {
                delta += rate * h.covered_ms as f64;
                span += h.covered_ms;
            }
        }
        if delta <= 0.0 || span <= 0 {
            return None;
        }
        let average = delta / span as f64;
        Some(std::array::from_fn(|h| {
            self.hours[h]
                .rate_per_hour
                .map(|r| (r / average).clamp(0.0, 2.0))
        }))
    }
}

struct Pace {
    change: f64,
    remaining: f64,
    since: i64,
    t: i64,
    reset: i64,
}

impl Pace {
    fn adjusted<T: TimeZone>(
        &self,
        tz: &T,
        weights: [Option<f64>; 24],
        tail: &[timeline::Reading],
    ) -> Option<i64> {
        let mut known = false;
        let mut elapsed = 0.0;
        for pair in tail.windows(2) {
            let mut at = pair[0].sample.observed_ms;
            let end = pair[1].sample.observed_ms;
            let mut active = 0.0;
            while at < end {
                let (hour, until) = hour_end(tz, at, end)?;
                known |= weights[hour].is_some();
                active += weights[hour].unwrap_or(1.0) * (until - at) as f64;
                at = until;
            }
            if active == 0.0 && pair[1].delta? > 0.0 {
                return None;
            }
            elapsed += active;
        }
        if !known || elapsed * 4.0 < (self.t - self.since) as f64 {
            return None;
        }
        let mut left = self.remaining * elapsed / self.change;
        let mut at = self.t;
        let mut evidence = false;
        while at < self.reset {
            let (hour, until) = hour_end(tz, at, self.reset)?;
            let weight = weights[hour].unwrap_or(1.0);
            evidence |= weights[hour].is_some_and(|w| w > 0.0);
            let capacity = weight * (until - at) as f64;
            if weight > 0.0 && left <= capacity {
                return evidence.then(|| at + (left / weight).ceil() as i64);
            }
            left -= capacity;
            at = until;
        }
        evidence.then_some(self.reset)
    }
}

// Integrate elapsed UTC time, including repeated or skipped local hours.
fn hour_end<T: TimeZone>(tz: &T, at: i64, limit: i64) -> Option<(usize, i64)> {
    let local = tz.timestamp_millis_opt(at).single()?;
    let hour = local.hour() as usize;
    let spent = i64::from(local.minute()) * MINUTE
        + i64::from(local.second()) * 1000
        + i64::from(local.nanosecond()) / 1_000_000;
    let mut end = limit.min(at + HOUR - spent);
    let mut low = at;
    if tz.timestamp_millis_opt(end - 1).single()?.hour() as usize != hour {
        while end - low > 1 {
            let mid = low + (end - low) / 2;
            if tz.timestamp_millis_opt(mid).single()?.hour() as usize == hour {
                low = mid;
            } else {
                end = mid;
            }
        }
    }
    Some((hour, end))
}

pub fn forecast<T: TimeZone>(timeline: &Timeline, tz: &T, sample: Sample, now: i64) -> Forecast {
    let mut output = Forecast::unknown(Reason::Insufficient);
    let t = sample.observed_ms;
    if !sample.valid() || t > now {
        return Forecast::unknown(Reason::Invalid);
    }
    if sample.resets_at_ms.is_some_and(|r| r <= now) {
        return Forecast::unknown(Reason::Waiting);
    }
    if now - t > STALE_MS {
        return Forecast::unknown(Reason::Stale);
    }
    if sample.used_percent == 100.0 {
        output.status = ForecastStatus::Depleted;
        output.reason = None;
        return output;
    }
    if timeline.minutes == 0 {
        return Forecast::unknown(Reason::UnknownPeriod);
    }
    let Some(reset) = sample.resets_at_ms else {
        return Forecast::unknown(Reason::MissingReset);
    };
    if !valid_reset(t, reset, timeline.minutes) {
        return Forecast::unknown(Reason::Invalid);
    }
    if now - t > MAX_GAP_MS {
        return Forecast::unknown(Reason::NeedsUpdate);
    }
    let rows = &timeline.readings;
    let end = rows.partition_point(|r| r.sample.observed_ms <= t);
    let rows = &rows[..end];
    let Some(last) = rows.last() else {
        return output;
    };
    if last.sample.observed_ms != t
        || last.sample.used_percent != sample.used_percent
        || last.sample.resets_at_ms != sample.resets_at_ms
    {
        return Forecast::unknown(Reason::Interrupted);
    }
    let lookback = match WindowKind::for_minutes(timeline.minutes) {
        WindowKind::FiveHour => HOUR,
        WindowKind::SevenDay => 6 * HOUR,
        _ => (i64::from(timeline.minutes) * MINUTE / 5).min(6 * HOUR),
    };
    let mut index = rows.len() - 1;
    let mut rises = 0;
    let mut change = 0.0;
    while index > 0 && rows[index - 1].sample.observed_ms >= t - lookback {
        let current = &rows[index];
        let Some(delta) = current.delta.filter(|_| !current.recovering) else {
            if !current.new_period {
                output.reason = Some(Reason::Interrupted);
            }
            break;
        };
        if delta > 0.0 {
            rises += 1;
        }
        change += delta;
        index -= 1;
    }
    let since = rows[index].sample.observed_ms;
    output.samples = rows.len() - index;
    output.span_ms = t - since;
    if output.samples < 3 || rises < 2 || output.span_ms < 10 * MINUTE {
        return output;
    }
    let remaining = 100.0 - sample.used_percent;
    let pace = Pace {
        change,
        remaining,
        since,
        t,
        reset,
    };
    let rate = change * HOUR as f64 / output.span_ms as f64;
    if rate <= 0.0 || !rate.is_finite() {
        return output;
    }
    let adjusted = Habits::new(timeline, tz, since)
        .weights()
        .and_then(|w| pace.adjusted(tz, w, &rows[index..]));
    let exhaust = adjusted.unwrap_or_else(|| {
        let delta_ms = (remaining * output.span_ms as f64 / change).ceil();
        t + (delta_ms as i64).min(reset - t)
    });
    output.rate_per_hour = Some(rate);
    output.adjusted = adjusted.is_some();
    output.reason = None;
    if exhaust <= now {
        output.reason = Some(Reason::NeedsUpdate);
    } else if exhaust >= reset {
        output.status = ForecastStatus::UntilReset;
    } else {
        output.status = ForecastStatus::BeforeReset;
        output.exhausted_ms = Some(exhaust);
    }
    output
}
