use super::*;
use chrono::{Days, NaiveDate, TimeZone};

pub(super) struct Reading {
    pub sample: Sample,
    pub period_anchor_ms: Option<i64>,
    pub delta: Option<f64>,
    pub new_period: bool,
    pub correction: bool,
    pub recovering: bool,
}

pub struct Timeline {
    pub(super) readings: Vec<Reading>,
    pub(super) minutes: u32,
}

impl Timeline {
    /// Project strictly ordered observations. A correction can only earn back
    /// the area above the old high-water mark, even after a long idle gap.
    pub fn new(minutes: u32, samples: impl IntoIterator<Item = Sample>) -> Self {
        let mut readings: Vec<Reading> = Vec::new();
        let mut anchor = None;
        let mut peak = 0.0_f64;
        let mut correcting = false;
        let mut broken = false;
        for sample in samples {
            let t = sample.observed_ms;
            let previous = readings.last().map(|r| r.sample);
            if !sample.valid() {
                broken = true;
                continue;
            }
            if let Some(prev) = previous {
                if t <= prev.observed_ms {
                    broken |= t < prev.observed_ms
                        || prev.used_percent != sample.used_percent
                        || prev.resets_at_ms != sample.resets_at_ms;
                    continue;
                }
            }
            let interrupted = sample.break_before || broken;
            let reset = sample.confirmed_reset(minutes);
            let change = match (anchor, previous.and_then(|p| p.resets_at_ms), reset) {
                (Some(first), Some(old), Some(new)) if !sample.rebase => {
                    period_change(first, old, t, new, minutes)
                }
                _ => PeriodChange::Unknown,
            };
            let used = sample.used_percent;
            if change != PeriodChange::Same {
                anchor = reset;
            }
            let mut reading = Reading {
                sample,
                period_anchor_ms: anchor,
                delta: None,
                new_period: !interrupted && change == PeriodChange::New,
                correction: false,
                recovering: false,
            };
            if let Some(prev) = previous.filter(|_| change == PeriodChange::Same) {
                reading.correction = used < prev.used_percent;
                reading.recovering = correcting;
                correcting = (correcting || reading.correction) && used <= peak;
                if !interrupted
                    && t - prev.observed_ms <= MAX_GAP_MS
                    && !reading.correction
                    && (!reading.recovering || used > peak)
                {
                    reading.delta = Some(used - peak);
                }
                peak = peak.max(used);
            } else {
                peak = used;
                correcting = false;
            }
            readings.push(reading);
            broken = false;
        }
        Self { readings, minutes }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrendPoint {
    pub observed_ms: i64,
    pub remaining: f64,
    pub resets_at_ms: Option<i64>,
    pub period_anchor_ms: Option<i64>,
    pub break_before: bool,
    pub new_period: bool,
    pub correction: bool,
}

/// Retain segment boundaries and extrema even when a bucket spans a change of period.
pub fn trend(timeline: &Timeline, start_ms: i64, days: &[HistoryDay]) -> Vec<TrendPoint> {
    let day_ends: Vec<_> = days.iter().filter_map(|day| day.last_ms).collect();
    let rows = &timeline.readings;
    let rows = &rows[rows.partition_point(|p| p.sample.observed_ms < start_ms)..];
    let mut points = vec![];
    let bucket = rows.len().div_ceil(600).max(1);
    let boundary = |k: usize| {
        if k == 0 || k >= rows.len() {
            return true;
        }
        let prev = &rows[k - 1];
        let r = &rows[k];
        // Missing reset times form a scatter plot. Preserve changes between
        // plots and real gaps without materializing every isolated dot.
        r.sample.break_before
            || r.sample.observed_ms - prev.sample.observed_ms > MAX_GAP_MS
            || r.recovering
            || r.correction
            || r.new_period
            || (r.delta.is_none()
                && (prev.sample.resets_at_ms.is_some() || r.sample.resets_at_ms.is_some()))
    };
    for (i, chunk) in rows.chunks(bucket).enumerate() {
        let Some(min) = chunk
            .iter()
            .min_by(|x, y| x.sample.used_percent.total_cmp(&y.sample.used_percent))
        else {
            continue;
        };
        let Some(max) = chunk
            .iter()
            .max_by(|x, y| x.sample.used_percent.total_cmp(&y.sample.used_percent))
        else {
            continue;
        };
        for (j, r) in chunk.iter().enumerate() {
            let k = i * bucket + j;
            if j == 0
                || j + 1 == chunk.len()
                || boundary(k)
                || boundary(k + 1)
                || std::ptr::eq(min, r)
                || std::ptr::eq(max, r)
                || day_ends.binary_search(&r.sample.observed_ms).is_ok()
            {
                points.push(TrendPoint {
                    observed_ms: r.sample.observed_ms,
                    remaining: 100.0 - r.sample.used_percent,
                    resets_at_ms: r.sample.resets_at_ms,
                    period_anchor_ms: r.period_anchor_ms,
                    break_before: k == 0 || r.delta.is_none() || r.recovering,
                    new_period: r.new_period,
                    correction: r.correction,
                });
            }
        }
    }
    points
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DayReason {
    NoSamples,
    SingleSample,
    UnknownPeriod,
    MissingReset,
    NoIntervals,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryDay {
    pub date: String,
    pub samples: usize,
    pub delta: Option<f64>,
    pub reason: Option<DayReason>,
    pub covered_ms: i64,
    pub duration_ms: i64,
    pub gaps: usize,
    pub new_periods: usize,
    pub corrections: usize,
    pub first_ms: Option<i64>,
    pub last_ms: Option<i64>,
}

fn midnight<T: TimeZone>(tz: &T, date: NaiveDate) -> Option<i64> {
    // Some jurisdictions change offsets at midnight, including skipping it entirely.
    (0..=1440).find_map(|m| {
        let at = date
            .and_hms_opt(0, 0, 0)?
            .checked_add_signed(chrono::Duration::minutes(m))?;
        Some(tz.from_local_datetime(&at).earliest()?.timestamp_millis())
    })
}

fn start_date<T: TimeZone>(tz: &T, now: i64, n: u8) -> Option<NaiveDate> {
    let today = tz.timestamp_millis_opt(now).single()?.date_naive();
    today.checked_sub_days(Days::new(u64::from(n.checked_sub(1)?)))
}

pub fn calendar_start<T: TimeZone>(tz: &T, now: i64, n: u8) -> Option<i64> {
    midnight(tz, start_date(tz, now, n)?)
}

pub fn days<T: TimeZone>(
    timeline: &Timeline,
    tz: &T,
    now: i64,
    n: u8,
) -> Option<(Vec<HistoryDay>, f64)> {
    let mut date = start_date(tz, now, n)?;
    let mut bounds = vec![midnight(tz, date)?];
    let mut days = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let next = date.succ_opt()?;
        let end = midnight(tz, next)?;
        let duration_ms = end - *bounds.last()?;
        days.push(HistoryDay {
            date: date.to_string(),
            duration_ms,
            samples: 0,
            delta: None,
            reason: None,
            covered_ms: 0,
            gaps: 0,
            new_periods: 0,
            corrections: 0,
            first_ms: None,
            last_ms: None,
        });
        bounds.push(end);
        date = next;
    }

    let mut unassigned = 0.0;
    let mut prev_ms = None;
    let mut has_reset = vec![false; days.len()];
    for r in &timeline.readings {
        let t = r.sample.observed_ms;
        let from = prev_ms.replace(t);
        if t > now || t < bounds[0] {
            continue;
        }
        let index = bounds.partition_point(|b| *b <= t).checked_sub(1)?;
        let day = days.get_mut(index)?;
        has_reset[index] |= r.sample.resets_at_ms.is_some();
        day.samples += 1;
        day.first_ms.get_or_insert(t);
        day.last_ms = Some(t);
        day.new_periods += usize::from(r.new_period);
        day.corrections += usize::from(r.correction);
        if let (Some(start), Some(delta)) = (from, r.delta) {
            let Some(interval) = bounds.partition_point(|b| *b <= start).checked_sub(1) else {
                if t > bounds[0] {
                    unassigned += delta;
                    day.gaps += 1;
                }
                continue;
            };
            if t <= bounds[interval + 1] {
                let target = &mut days[interval];
                *target.delta.get_or_insert(0.0) += delta;
                target.covered_ms += t - start;
            } else {
                unassigned += delta;
                days[interval].gaps += 1;
                days[index].gaps += 1;
            }
        } else if from.is_some() && !r.new_period {
            day.gaps += 1;
        }
    }
    for (day, reset) in days.iter_mut().zip(has_reset) {
        if day.delta.is_none() {
            day.reason = Some(match day.samples {
                0 => DayReason::NoSamples,
                1 => DayReason::SingleSample,
                _ if timeline.minutes == 0 => DayReason::UnknownPeriod,
                _ if !reset => DayReason::MissingReset,
                _ => DayReason::NoIntervals,
            });
        }
    }
    Some((days, unassigned))
}
