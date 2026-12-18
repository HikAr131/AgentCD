use super::*;
use chrono::{FixedOffset, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Utc};
const MIDNIGHT: i64 = 1_767_225_600_000;
const T: i64 = MIDNIGHT + 10 * HOUR;

fn point(at: i64, used: f64, reset: i64) -> Sample {
    Sample {
        observed_ms: at,
        used_percent: used,
        resets_at_ms: Some(reset),
        break_before: false,
        rebase: false,
    }
}

fn window(used: f64, minutes: u32, reset: i64) -> QuotaWindow {
    QuotaWindow {
        name: None,
        kind: WindowKind::for_minutes(minutes),
        minutes: Some(minutes),
        used_percent: used,
        resets_at_ms: Some(reset),
        reset_estimated: false,
    }
}

fn current(w: &QuotaWindow, now: i64) -> Insight {
    Insight::current(SourceId::Codex, 0, w, Some(T), now, None)
}

fn recent(used: &[f64], minutes: i64, reset: i64) -> Vec<Sample> {
    used.iter()
        .enumerate()
        .map(|(i, u)| {
            point(
                T - (used.len() - 1 - i) as i64 * minutes * MINUTE,
                *u,
                reset,
            )
        })
        .collect()
}

fn predict(points: &[Sample], now: i64) -> Forecast {
    forecast(
        &Timeline::new(300, points.iter().copied()),
        &Utc,
        *points.last().unwrap(),
        now,
    )
}

#[test]
fn strict_keys_values_and_time() {
    let mut w = window(25., 10_080, T + HOUR);
    for u in [0., 0.2, 99.8, 100.] {
        w.used_percent = u;
        assert!(Sample::from_window(&w, T, T).is_some());
    }
    for u in [-0.1, 100.01, f64::NAN, f64::INFINITY] {
        w.used_percent = u;
        assert!(Sample::from_window(&w, T, T).is_none());
    }
    w.used_percent = 22.;
    w.kind = WindowKind::ModelWeek;
    w.name = Some("fAbLe".into());
    assert_eq!(model_key(SourceId::Claude, &w), Some("Fable"));
    assert!(SeriesKey::for_window(SourceId::Claude, &w).is_some());
    assert!(SeriesKey::for_window(SourceId::Codex, &w).is_none());
    w.kind = WindowKind::SevenDay;
    for name in ["Gemini", "Gemini Argon", "Claude/GPT"] {
        w.name = Some(name.into());
        assert!(SeriesKey::for_window(SourceId::Antigravity, &w).is_some());
        assert!(SeriesKey::for_window(SourceId::Claude, &w).is_none());
    }
    w.name = Some("Gemini private".into());
    assert!(SeriesKey::for_window(SourceId::Antigravity, &w).is_none());
    assert_eq!(current(&w, T).reason, Some(Reason::UnknownModel));
    w.name = None;
    assert!(Sample::from_window(&w, T + 1, T).is_none());
    w.resets_at_ms = Some(0);
    assert!(Sample::from_window(&w, T, T).is_none());
}

#[test]
fn immutable_ratio_and_daily_allowance() {
    for (used, expected) in [(40., 1.0), (60., 1.5)] {
        let w = window(used, 300, T + 3 * HOUR);
        for now in [T, T + HOUR] {
            let item = current(&w, now);
            assert_eq!(item.even_percent, Some(40.));
            assert_eq!(item.ratio, Some(expected));
            assert!(!item.per_day);
            assert_eq!(item.allowance, Some(100. - used));
        }
    }
    let item = current(&window(40., 10_080, T + 72 * HOUR), T);
    assert_eq!(item.allowance, Some(20.));
    assert!(item.per_day);
    let w = window(40., 300, T + 4 * HOUR);
    assert_eq!(current(&w, T).allowance, Some(60.));
    assert_eq!(current(&w, T + HOUR + 1).reason, Some(Reason::Stale));
    assert_eq!(current(&w, T + 4 * HOUR).reason, Some(Reason::Waiting));
    assert_eq!(current(&w, T - 1).reason, Some(Reason::Invalid));
    assert_eq!(
        current(&window(0., 300, T + 5 * HOUR), T).reason,
        Some(Reason::JustStarted)
    );
    assert_eq!(
        current(&window(50., 300, T + 5 * HOUR + 1), T).reason,
        Some(Reason::Invalid)
    );
    assert_eq!(
        current(&window(50., 300, T - 1), T).reason,
        Some(Reason::Invalid)
    );
    assert_eq!(
        current(&window(20., 0, T + HOUR), T).reason,
        Some(Reason::UnknownPeriod)
    );
    let mut unknown = w;
    unknown.resets_at_ms = None;
    let item = current(&unknown, T);
    assert_eq!(item.reason, Some(Reason::MissingReset));
    assert!(item.ratio.is_none() && item.allowance.is_none());
}

#[test]
fn anchored_period_tolerance_and_new_period() {
    let reset = T + HOUR;
    assert_eq!(
        period_change(reset, reset, T, reset + MINUTE, 300),
        PeriodChange::Same
    );
    assert_eq!(
        period_change(reset, reset + MINUTE, T, reset + MINUTE + 1, 300),
        PeriodChange::Unknown
    );
    assert_eq!(
        period_change(reset, reset, reset, reset + 5 * HOUR, 300),
        PeriodChange::New
    );
    assert_eq!(
        period_change(reset, reset, reset, reset + 5 * HOUR - MINUTE - 1, 300),
        PeriodChange::Unknown
    );
    assert_eq!(
        period_change(reset, reset, reset - 1, reset + 5 * HOUR, 300),
        PeriodChange::Unknown
    );
}

#[test]
fn trend_recovery_periods_and_coverage() {
    for (values, expected) in [(&[20., 25., 25.][..], 5.), (&[20., 25., 22., 26.], 6.)] {
        let timeline = Timeline::new(300, recent(values, 5, T + HOUR));
        let d = days(&timeline, &Utc, T, 1).unwrap().0.remove(0);
        assert_eq!(d.delta, Some(expected));
        if values.len() == 4 {
            assert_eq!(d.corrections, 1);
            let p = trend(&timeline, 0, &[]);
            assert!(p[2].break_before && p[2].correction && p[3].break_before);
        }
    }
    let timeline = Timeline::new(
        300,
        [
            point(T - 10 * MINUTE, 90., T),
            point(T - 5 * MINUTE, 95., T),
            point(T, 6., T + 5 * HOUR),
            point(T + 5 * MINUTE, 10., T + 5 * HOUR),
        ],
    );
    let d = days(&timeline, &Utc, T + HOUR, 1).unwrap().0.remove(0);
    assert_eq!((d.delta, d.new_periods), (Some(9.), 1));
    let mut points = vec![];
    for i in 0..3 {
        let start = T + 5 * i * HOUR;
        points.push(point(start, 0., start + 5 * HOUR));
        points.push(point(start + 5 * MINUTE, 60., start + 5 * HOUR));
    }
    let d = days(&Timeline::new(300, points), &Utc, T + 11 * HOUR, 1)
        .unwrap()
        .0
        .remove(0);
    assert_eq!(d.delta, Some(180.));
}

#[test]
fn gaps_singletons_missing_reset_hold_and_conflicts() {
    for (span, expected) in [(30, Some(0.)), (31, None)] {
        let timeline = Timeline::new(300, recent(&[20., 20.], span, T + HOUR));
        let d = days(&timeline, &Utc, T, 1).unwrap().0.remove(0);
        assert_eq!(d.delta, expected);
    }
    let mut points = recent(&[20., 28.], 10, T + HOUR);
    points[0].resets_at_ms = None;
    let timeline = Timeline::new(300, points);
    let report = days(&timeline, &Utc, T, 2).unwrap().0;
    assert_eq!(
        (report[0].samples, report[1].samples, report[1].delta),
        (0, 2, None)
    );
    for conflict in [true, false] {
        let a = point(T - MINUTE, 20., T + HOUR);
        let b = Sample {
            used_percent: if conflict { 23. } else { 20. },
            ..a
        };
        let timeline = Timeline::new(300, [a, b, point(T, 30., T + HOUR)]);
        let d = days(&timeline, &Utc, T, 1).unwrap().0.remove(0);
        assert_eq!(d.samples, 2);
        assert_eq!(d.delta, (!conflict).then_some(10.));
    }
}

#[test]
fn midnight_and_time_zone_regrouping() {
    let at = MIDNIGHT;
    let first = point(at - 5 * MINUTE, 25., at + HOUR);
    let last = point(at + 5 * MINUTE, 29., at + HOUR);
    let timeline = Timeline::new(300, [first, last]);
    let (report, unassigned) = days(&timeline, &Utc, T, 2).unwrap();
    assert_eq!(unassigned, 4.);
    assert!(report.iter().all(|d| d.delta.is_none() && d.samples == 1));
    let east = FixedOffset::east_opt(3600).unwrap();
    let (report, unassigned) = days(&timeline, &east, T, 2).unwrap();
    assert_eq!((report[1].delta, unassigned), (Some(4.), 0.));
    let timeline = Timeline::new(300, [first, point(at, 26., at + HOUR), last]);
    let (report, unassigned) = days(&timeline, &Utc, T, 2).unwrap();
    assert_eq!(
        (report[0].delta, report[1].delta, unassigned),
        (Some(1.), Some(3.), 0.)
    );
}

// UTC+00 jumps to UTC+01 at 02:00 UTC on day one and back at 02:00 UTC on day two.
#[derive(Clone, Copy)]
struct TransitionZone;

impl TimeZone for TransitionZone {
    type Offset = FixedOffset;

    fn from_offset(_: &Self::Offset) -> Self {
        Self
    }

    fn offset_from_local_date(&self, date: &NaiveDate) -> LocalResult<Self::Offset> {
        self.offset_from_local_datetime(&date.and_time(chrono::NaiveTime::MIN))
    }

    fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<Self::Offset> {
        let mut matches = [3600, 0].into_iter().filter_map(|seconds| {
            let offset = FixedOffset::east_opt(seconds)?;
            let utc = local.checked_sub_offset(offset)?;
            (self.offset_from_utc_datetime(&utc) == offset).then_some(offset)
        });
        match (matches.next(), matches.next()) {
            (Some(a), Some(b)) => LocalResult::Ambiguous(a, b),
            (Some(a), None) => LocalResult::Single(a),
            _ => LocalResult::None,
        }
    }

    fn offset_from_utc_date(&self, date: &NaiveDate) -> Self::Offset {
        self.offset_from_utc_datetime(&date.and_time(chrono::NaiveTime::MIN))
    }

    fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> Self::Offset {
        let t = utc.and_utc().timestamp_millis();
        let summer = (MIDNIGHT + 2 * HOUR..MIDNIGHT + DAY + 2 * HOUR).contains(&t);
        FixedOffset::east_opt(if summer { 3600 } else { 0 }).unwrap()
    }
}

#[test]
fn local_days_follow_missing_and_repeated_hours() {
    assert!(matches!(
        TransitionZone.with_ymd_and_hms(2026, 1, 1, 2, 30, 0),
        LocalResult::None
    ));
    let repeated = TransitionZone.with_ymd_and_hms(2026, 1, 2, 2, 30, 0);
    let early = repeated.earliest().unwrap().timestamp_millis();
    let late = repeated.latest().unwrap().timestamp_millis();
    assert_eq!(late - early, HOUR);
    let timeline = Timeline::new(
        300,
        [
            point(early, 10., late + HOUR),
            point(early + 10 * MINUTE, 12., late + HOUR),
            point(late, 15., late + HOUR),
            point(late + 10 * MINUTE, 18., late + HOUR),
        ],
    );
    let (report, _) = days(&timeline, &TransitionZone, T + DAY, 2).unwrap();
    assert_eq!(report[0].duration_ms, 23 * HOUR);
    assert_eq!(report[1].duration_ms, 25 * HOUR);
    assert_eq!(report[1].covered_ms, 20 * MINUTE);
    assert_eq!(report[1].delta, Some(5.));
}

#[test]
fn forecast_baseline_requirements_and_depletion() {
    for reset in [T + HOUR, T + 90 * MINUTE, T + 3 * HOUR] {
        let result = predict(&recent(&[60., 65., 70.], 15, reset), T);
        assert_eq!(result.rate_per_hour, Some(20.));
        assert_eq!(result.samples, 3);
        assert_eq!(result.span_ms, 30 * MINUTE);
        if reset > T + 90 * MINUTE {
            assert_eq!(result.exhausted_ms, Some(T + 90 * MINUTE));
            assert_eq!(result.status, ForecastStatus::BeforeReset);
        } else {
            assert_eq!(result.status, ForecastStatus::UntilReset);
            assert!(result.exhausted_ms.is_none());
        }
    }
    for (values, interval) in [
        (&[10., 25.][..], 15),
        (&[10., 20., 25.], 4),
        (&[10., 10., 15.], 15),
        (&[10., 10., 10.], 15),
        (&[10., 20., 25.], 31),
        (&[25., 10., 27., 28.], 5),
    ] {
        let result = predict(&recent(values, interval, T + HOUR), T);
        assert_eq!(result.status, ForecastStatus::Unknown);
        assert!(result.exhausted_ms.is_none());
    }
    let nearly = recent(&[60., 80., 99.], 15, T + 3 * HOUR);
    assert_eq!(
        predict(&nearly, T + MINUTE).reason,
        Some(Reason::NeedsUpdate)
    );
    assert_eq!(predict(&nearly, T + HOUR + 1).reason, Some(Reason::Stale));
    assert_eq!(
        predict(&recent(&[100.], 0, T + HOUR), T).status,
        ForecastStatus::Depleted
    );
}

fn trained(n: i64, matching_days: i64, flat: bool) -> Vec<Sample> {
    let mut samples = Vec::new();
    for day in (1..=n).rev() {
        for (hour, delta) in [
            (9, 5.),
            (10, 5.),
            (11, 0.),
            (12, 0.),
            (13, 5.),
            (14, 10.),
            (15, 10.),
        ] {
            if hour == 9 && day > matching_days {
                continue;
            }
            let start = MIDNIGHT - day * DAY + hour * HOUR;
            let mut a = point(start, 0., start + HOUR);
            a.break_before = true;
            samples.push(a);
            samples.push(point(
                start + 30 * MINUTE,
                if flat { 0. } else { delta },
                start + HOUR,
            ));
        }
    }
    samples.extend(recent(&[60., 65., 70.], 15, T + 4 * HOUR));
    samples
}

#[test]
fn habits_exclude_recent_activity_and_require_enough_days() {
    for (n, matching, flat, adjusted) in [
        (6, 6, false, false),
        (7, 2, false, false),
        (7, 3, false, true),
        (7, 7, true, false),
    ] {
        let points = trained(n, matching, flat);
        let result = predict(&points, T);
        assert_eq!(result.adjusted, adjusted);
        assert_eq!(
            result.exhausted_ms,
            Some(T + if adjusted { 210 } else { 90 } * MINUTE)
        );
    }
    let mut conflict = trained(7, 7, false);
    let len = conflict.len();
    for p in &mut conflict[len - 3..] {
        p.observed_ms += 2 * HOUR;
    }
    assert!(!predict(&conflict, T + 2 * HOUR).adjusted);
}

#[test]
fn replay_uses_only_past_data() {
    let samples = trained(7, 7, false);
    let mut future = samples.clone();
    future.push(point(T + MINUTE, 100., T + 4 * HOUR));
    let timeline = Timeline::new(300, future);
    let before = predict(&samples, T);
    let replay = forecast(&timeline, &Utc, *samples.last().unwrap(), T);
    assert_eq!(before.exhausted_ms, replay.exhausted_ms);
    assert_eq!(before.status, replay.status);
    assert_eq!(before.adjusted, replay.adjusted);
}

#[test]
fn corrections_restart_only_above_the_prior_peak() {
    let readings = recent(&[20., 30., 15., 30., 35., 40.], 5, T + HOUR);
    let result = predict(&readings, T);
    assert_eq!(result.samples, 2);
    assert_eq!(result.status, ForecastStatus::Unknown);
}

#[test]
fn review_daily_and_hourly_nulls_explain_what_is_missing() {
    let a = point(T, 10., T + HOUR);
    let b = point(T + MINUTE, 15., T + HOUR);
    for (minutes, observations, reason) in [
        (300, vec![], "noSamples"),
        (300, vec![a], "singleSample"),
        (0, vec![a, b], "unknownPeriod"),
        (
            300,
            vec![
                Sample {
                    resets_at_ms: None,
                    ..a
                },
                Sample {
                    resets_at_ms: None,
                    ..b
                },
            ],
            "missingReset",
        ),
        (
            300,
            vec![
                a,
                Sample {
                    break_before: true,
                    ..b
                },
            ],
            "noIntervals",
        ),
    ] {
        let timeline = Timeline::new(minutes, observations);
        let (report, _) = days(&timeline, &Utc, T + MINUTE, 1).unwrap();
        assert_eq!(serde_json::to_value(&report[0]).unwrap()["reason"], reason);
    }
    let valid = Timeline::new(300, [a, b]);
    let (report, _) = days(&valid, &Utc, T + MINUTE, 1).unwrap();
    assert!(serde_json::to_value(&report[0]).unwrap()["reason"].is_null());
    let hours = Habits::new(&valid, &Utc, T + MINUTE);
    assert_eq!(
        serde_json::to_value(&hours.hours[10]).unwrap()["reason"],
        "insufficientDays"
    );
    let enough = Habits::new(&Timeline::new(300, trained(7, 7, false)), &Utc, T);
    assert_eq!(
        serde_json::to_value(&enough.hours[0]).unwrap()["reason"],
        "insufficientCoverage"
    );
    assert!(serde_json::to_value(&enough.hours[10]).unwrap()["reason"].is_null());
}

#[test]
fn review_first_visible_day_retains_its_unassigned_crossing() {
    let start = MIDNIGHT - 6 * DAY;
    for (offset, unassigned, gap) in [(5, 5., 1), (0, 0., 0)] {
        let line = Timeline::new(
            300,
            [
                point(start - 5 * MINUTE, 20., start + HOUR),
                point(start + offset * MINUTE, 25., start + HOUR),
            ],
        );
        let (report, extra) = days(&line, &Utc, T, 7).unwrap();
        assert_eq!(extra, unassigned);
        assert_eq!(report[0].gaps, gap);
        assert_eq!(report[0].delta, None);
    }
}

#[test]
fn review_interruption_preserves_the_same_period_high_water_mark() {
    for (last, expected) in [(50., 10.), (55., 15.)] {
        let mut points = recent(&[40., 50., 30., last], 5, T + HOUR);
        points[2].break_before = true;
        points[2].resets_at_ms = Some(T + HOUR + MINUTE);
        let timeline = Timeline::new(300, points);
        let (report, _) = days(&timeline, &Utc, T, 1).unwrap();
        assert_eq!(report[0].delta, Some(expected));
        let points = trend(&timeline, 0, &report);
        assert!(points[2].break_before);
        assert_eq!(points[2].period_anchor_ms, Some(T + HOUR));
    }
}

#[test]
fn review_an_older_observation_breaks_the_next_delta() {
    let timeline = Timeline::new(
        300,
        [
            point(T, 40., T + HOUR),
            point(T - 5 * MINUTE, 55., T + HOUR),
            point(T + MINUTE, 60., T + HOUR),
        ],
    );
    let (report, _) = days(&timeline, &Utc, T + MINUTE, 1).unwrap();
    assert_eq!(report[0].delta, None);
    assert_eq!(report[0].samples, 2);
}

#[test]
fn review_trend_uses_the_first_valid_reset_as_period_anchor() {
    let reset = T + HOUR;
    let mut points = Vec::new();
    for (i, drift) in [0, MINUTE, -MINUTE, MINUTE + 1].into_iter().enumerate() {
        points.push(point(T + i as i64 * MINUTE, 10. + i as f64, reset + drift));
    }
    points.push(Sample {
        resets_at_ms: None,
        ..point(T + 5 * MINUTE, 20., reset)
    });
    let series = Timeline::new(300, points);
    let rows = serde_json::to_value(trend(&series, T + MINUTE, &[])).unwrap();
    assert_eq!(rows[0]["periodAnchorMs"], reset);
    assert_eq!(rows[1]["periodAnchorMs"], reset);
    assert_eq!(rows[2]["periodAnchorMs"], reset + MINUTE + 1);
    assert!(rows[3]["periodAnchorMs"].is_null());
}

#[test]
fn dense_discrete_points_preserve_extrema_without_joining() {
    let readings = (0..5000).map(|i| Sample {
        observed_ms: T + i * MINUTE,
        used_percent: if i == 1451 { 98. } else { 10. },
        resets_at_ms: None,
        break_before: i == 2789,
        rebase: false,
    });
    let line = Timeline::new(10080, readings);
    let points = trend(&line, 0, &[]);
    assert!(points.len() < 2500 && points.iter().all(|p| p.break_before));
    assert!(points.iter().any(|p| p.observed_ms == T + 2789 * MINUTE));
    assert!(points.iter().any(|p| p.remaining == 2.));
    assert_eq!(points.first().unwrap().observed_ms, T);
    assert_eq!(points.last().unwrap().observed_ms, T + 4999 * MINUTE);
}

#[test]
fn day_by_day_replay_scores_only_comparable_predictions() {
    let mut readings = Vec::new();
    let mut predictions = 0;
    let mut false_safe = 0;
    let mut errors = Vec::new();
    for day in 0..6 {
        let (used, reset, actual) = match day % 3 {
            0 => ([60., 65., 70.], 180, 80),
            1 => ([20., 21., 22.], 60, 45),
            _ => ([90., 90., 90.], 120, 10),
        };
        let now = T + day * DAY;
        let at = now + reset * MINUTE;
        for (i, u) in used.into_iter().enumerate() {
            readings.push(point(now - (2 - i as i64) * 15 * MINUTE, u, at));
        }
        let prediction = predict(&readings, now);
        let depleted = now + actual * MINUTE;
        readings.push(point(depleted, 100., at));
        if prediction.status != ForecastStatus::Unknown {
            predictions += 1;
        }
        if prediction.status == ForecastStatus::UntilReset && depleted < at {
            false_safe += 1;
        }
        if let Some(estimate) = prediction.exhausted_ms {
            errors.push(estimate.abs_diff(depleted) / MINUTE as u64);
        }
    }
    assert_eq!((predictions, false_safe), (4, 2));
    assert_eq!(errors, [10, 10]);
}
