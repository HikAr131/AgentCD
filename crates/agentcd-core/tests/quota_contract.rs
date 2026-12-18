use agentcd_core::{
    analytics::{days, forecast, Insight, Sample, Timeline},
    QuotaWindow, SourceId,
};
use chrono::Utc;
use serde_json::{json, Value};

#[test]
fn browser_timers_expire_with_the_core() {
    use agentcd_core::analytics::{MAX_GAP_MS, STALE_MS};
    let timers: Value =
        serde_json::from_str(include_str!("../../../src/logic/timing.json")).unwrap();
    assert_eq!(timers["freshMs"], STALE_MS);
    assert_eq!(timers["forecastMs"], MAX_GAP_MS);
}

#[test]
fn analytics_match_dashboard_fixture() {
    let case: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/quota-window.json")).unwrap();
    let now = case["insight"]["observedMs"].as_i64().unwrap();
    let window = QuotaWindow {
        name: None,
        kind: serde_json::from_value(case["window"]["kind"].clone()).unwrap(),
        minutes: Some(300),
        used_percent: case["window"]["usedPercent"].as_f64().unwrap(),
        resets_at_ms: case["window"]["resetsAtMs"].as_i64(),
        reset_estimated: false,
    };
    let mut current = Insight::current(SourceId::Codex, 0, &window, Some(now), now, None);
    let used = case["used"].as_array().unwrap();
    let samples: Vec<_> = used
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let mut w = window.clone();
            w.used_percent = value.as_f64().unwrap();
            let time = now - (used.len() - 1 - i) as i64 * case["intervalMs"].as_i64().unwrap();
            Sample::from_window(&w, time, now).unwrap()
        })
        .collect();
    let timeline = Timeline::new(window.minutes.unwrap(), samples.iter().copied());
    current.forecast = forecast(&timeline, &Utc, *samples.last().unwrap(), now);
    assert_eq!(json!(current), case["insight"]);
    let (rows, _) = days(&timeline, &Utc, now, 7).unwrap();
    assert_eq!(json!(rows.last().unwrap()), case["day"]);
}
