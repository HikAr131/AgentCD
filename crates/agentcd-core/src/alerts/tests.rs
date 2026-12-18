use super::*;
use crate::WindowKind;

const T: i64 = 1_800_000_000_000;
const MIN: i64 = 60_000;
const WEEK: i64 = 10_080 * MIN;
const C: SourceId = SourceId::Codex;
const A: SourceId = SourceId::Antigravity;
const H: SourceId = SourceId::Claude;

fn window(remaining: f64, reset: Option<i64>) -> QuotaWindow {
    QuotaWindow {
        kind: WindowKind::SevenDay,
        name: None,
        minutes: Some(10_080),
        used_percent: 100. - remaining,
        resets_at_ms: reset,
        reset_estimated: false,
    }
}

fn read(engine: &mut Engine, source: SourceId, at: i64, left: f64, reset: Option<i64>) {
    let mut w = window(left, reset);
    let origin = match source {
        SourceId::Codex => Origin::CodexRollout,
        SourceId::Claude => Origin::ClaudeDesktopCache,
        SourceId::Antigravity => {
            w.name = Some("Gemini".into());
            Origin::AgyServer
        }
    };
    engine.observe(source, origin, None, at, &[w], at);
}

fn take(engine: &mut Engine, now: i64) -> Vec<Kind> {
    engine
        .tick(now + 3_000)
        .into_iter()
        .map(|n| n.kind)
        .collect()
}

#[test]
fn older_fallback_or_plan_change_cancels_pending_model_alerts() {
    let desktop = Origin::ClaudeDesktopCache;
    for (next, plan) in [(Origin::ClaudeCodeCache, "A"), (desktop, "B")] {
        let mut e = Engine::default();
        let model = |remaining| QuotaWindow {
            kind: WindowKind::ModelWeek,
            name: Some("Fable".into()),
            ..window(remaining, None)
        };
        e.observe(H, desktop, Some("A"), T, &[model(35.)], T);
        e.observe(H, desktop, Some("A"), T + 100, &[model(18.)], T + 100);
        e.observe(H, next, Some(plan), T - MIN, &[window(35., None)], T + 200);
        assert!(take(&mut e, T + 100).is_empty());
        e.observe(H, next, Some(plan), T - 100, &[window(18., None)], T + 4000);
        assert_eq!(take(&mut e, T + 4000), vec![Kind::Low(20)]);
    }
}

#[test]
fn earlier_observation_cannot_bridge_a_crossing() {
    let mut e = Engine::default();
    read(&mut e, C, T, 35., None);
    e.observe(
        C,
        Origin::CodexRollout,
        None,
        T - MIN,
        &[window(40., None)],
        T + 100,
    );
    read(&mut e, C, T + 500, 18., None);
    assert!(take(&mut e, T + 500).is_empty());
    read(&mut e, C, T + 4000, 8., None);
    assert_eq!(take(&mut e, T + 4000), vec![Kind::Low(10)]);
}

#[test]
fn fraction_conversion_noise_survives_threshold_and_queue_recheck() {
    let mut rules = Rules::default();
    rules.defaults.low = vec![34, 10];
    let mut e = Engine::default();
    e.configure(&rules, &Pause::Off, T);
    for (index, (fraction, expected)) in [
        (0.35, None),
        (0.340000000001, None),
        (0.34, Some(34)),
        (0.1001, None),
        (0.10, Some(10)),
    ]
    .into_iter()
    .enumerate()
    {
        let at = T + index as i64 * MIN;
        let quota = QuotaWindow {
            name: Some("Gemini".into()),
            used_percent: (1.0 - fraction) * 100.0,
            ..window(0., None)
        };
        e.observe(A, Origin::AgyServer, None, at, &[quota], at);
        assert_eq!(
            take(&mut e, at),
            expected.map(Kind::Low).into_iter().collect::<Vec<_>>()
        );
    }
}

#[test]
fn switching_plan_does_not_inherit_peak_usage() {
    let mut engine = Engine::default();
    let at = T + 3 * MIN;
    for (time, plan, remaining, reset) in [
        (T, "A", 20., at),
        (T + MIN, "B", 90., at),
        (at, "B", 98., at + WEEK),
    ] {
        engine.observe(
            C,
            Origin::CodexRollout,
            Some(plan),
            time,
            &[window(remaining, Some(reset))],
            time,
        );
    }
    assert!(take(&mut engine, at).is_empty());
}

#[test]
fn reschedule_unsent_lead_after_calibration() {
    let mut rules = Rules::default();
    rules.defaults.before = vec![5];
    let mut engine = Engine::default();
    engine.configure(&rules, &Pause::Off, T);
    let at = T + 6 * MIN;
    read(&mut engine, C, T, 50., Some(at));
    assert!(engine.tick(T + MIN).is_empty());
    read(&mut engine, C, T + MIN + 1_000, 50., Some(at + 30_000));
    assert!(take(&mut engine, T + MIN).is_empty());
    let due = T + MIN + 30_000;
    assert!(engine.tick(due).is_empty());
    assert_eq!(take(&mut engine, due), vec![Kind::Before(5)]);
    read(&mut engine, C, due + 4_000, 50., Some(at + 58_000));
    assert!(take(&mut engine, T + 2 * MIN).is_empty());
}

#[test]
fn more_complete_read_at_same_instant_arms_reset_clock() {
    let mut rules = Rules::default();
    rules.defaults.before = vec![5];
    for together in [false, true] {
        let mut engine = Engine::default();
        engine.configure(&rules, &Pause::Off, T);
        let reset = Some(T + 6 * MIN);
        if together {
            engine.observe(
                C,
                Origin::CodexRollout,
                None,
                T,
                &[window(60., None), window(59., reset)],
                T,
            );
        } else {
            read(&mut engine, C, T, 60., None);
            read(&mut engine, C, T, 59., reset);
        }
        read(&mut engine, C, T, 60., None);
        engine.tick(T + MIN);
        assert_eq!(take(&mut engine, T + MIN), vec![Kind::Before(5)]);
    }
}

#[test]
fn starts_silent_and_consumes_all_crossed_levels_even_on_rebound() {
    for reset in [None, Some(T + 100 * MIN)] {
        let mut engine = Engine::default();
        for (step, (remaining, expected)) in [
            (35., None),
            (8., Some(10)),
            (23., None),
            (9., None),
            (4., Some(5)),
        ]
        .into_iter()
        .enumerate()
        {
            let now = T + step as i64 * MIN;
            read(&mut engine, C, now, remaining, reset);
            assert_eq!(
                take(&mut engine, now),
                expected.map(Kind::Low).into_iter().collect::<Vec<_>>()
            );
        }
        let mut restarted = Engine::default();
        read(&mut restarted, C, T, 8., reset);
        read(&mut restarted, C, T + MIN, 35., reset);
        read(&mut restarted, C, T + 2 * MIN, 9., reset);
        assert!(take(&mut restarted, T + 2 * MIN).is_empty());
    }
}

#[test]
fn compares_unrounded_values_and_uses_first_reset_as_anchor() {
    let mut e = Engine::default();
    let at = T + 10 * MIN;
    read(&mut e, C, T, 10.01, Some(at));
    read(&mut e, C, T + MIN, 10., Some(at + MIN));
    assert_eq!(take(&mut e, T + MIN), vec![Kind::Low(10)]);
    read(&mut e, C, T + 2 * MIN, 4., Some(at + MIN + 1));
    assert!(take(&mut e, T + 2 * MIN).is_empty());
    read(&mut e, C, T + 3 * MIN, 24., Some(at + MIN + 1));
    read(&mut e, C, T + 4 * MIN, 4., Some(at + MIN + 1));
    assert!(take(&mut e, T + 4 * MIN).is_empty());
}

#[test]
fn confirmation_only_after_half_used_and_within_grace() {
    let at = T + MIN;
    for (used, delay, show) in [
        (49., 0, false),
        (50., 0, true),
        (70., 5 * MIN, true),
        (70., 5 * MIN + 1, false),
    ] {
        let mut engine = Engine::default();
        read(&mut engine, C, T, 100. - used, Some(at));
        assert!(engine.tick(at).is_empty());
        let now = at + delay;
        read(&mut engine, C, now, 98., Some(at + WEEK));
        assert_eq!(
            take(&mut engine, now),
            if show { vec![Kind::Reset] } else { vec![] }
        );
        read(&mut engine, C, now + MIN, 8., Some(at + WEEK));
        assert_eq!(take(&mut engine, now + MIN), vec![Kind::Low(10)]);
    }
}

#[test]
fn newly_observed_missing_window_cannot_confirm_a_reset() {
    let mut e = Engine::default();
    let at = T + MIN;
    read(&mut e, C, T, 19., Some(at));
    let mut other = window(50., Some(at + 60 * MIN));
    other.kind = WindowKind::FiveHour;
    other.minutes = Some(300);
    e.observe(C, Origin::CodexRollout, None, at + 100, &[other], at + 100);
    read(&mut e, C, at + MIN, 97., Some(at + WEEK));
    assert!(take(&mut e, at + MIN).is_empty());
}

#[test]
fn repeated_expired_cache_waits_for_real_confirmation() {
    let mut e = Engine::default();
    let at = T + MIN;
    read(&mut e, C, T, 19., Some(at));
    e.observe(
        C,
        Origin::CodexRollout,
        None,
        T,
        &[window(19., Some(at))],
        at + 100,
    );
    assert!(e.tick(at + 5000).is_empty());
    read(&mut e, C, at + MIN, 97., Some(at + WEEK));
    assert_eq!(take(&mut e, at + MIN), vec![Kind::Reset]);
    read(&mut e, C, at + 2 * MIN, 96., Some(at + WEEK));
    assert!(take(&mut e, at + 2 * MIN).is_empty());
}

#[test]
fn pending_low_survives_a_clock_correction_and_unrelated_rule_change() {
    let mut e = Engine::default();
    let at = T + 10 * MIN;
    read(&mut e, C, T, 35., Some(at));
    read(&mut e, C, T + 500, 8., Some(at));
    read(&mut e, C, T + 800, 7., Some(at - 1000));
    let mut rules = Rules::default();
    rules.defaults.reset = false;
    e.configure(&rules, &Pause::Off, T + 1000);
    assert_eq!(take(&mut e, T + 500), vec![Kind::Low(10)]);
}

#[test]
fn sleep_skips_only_missed_leads_and_preserves_future_clock_alerts() {
    let mut rules = Rules::default();
    rules.defaults.before = vec![30, 15, 5];
    let mut e = Engine::default();
    e.configure(&rules, &Pause::Off, T);
    let at = T + 31 * MIN;
    read(&mut e, C, T, 35., Some(at));
    e.suspend(at - 14 * MIN);
    assert!(take(&mut e, at - 14 * MIN).is_empty());
    assert!(e.tick(at - 5 * MIN).is_empty());
    assert_eq!(take(&mut e, at - 5 * MIN), vec![Kind::Before(5)]);
    read(&mut e, C, at - 4 * MIN, 8., Some(at));
    assert!(take(&mut e, at - 4 * MIN).is_empty());
}

#[test]
fn rescheduling_or_waking_has_no_delayed_reminders() {
    let mut rules = Rules::default();
    rules.defaults.before = vec![30, 15, 5];
    let mut e = Engine::default();
    e.configure(&rules, &Pause::Off, T);
    let at = T + 31 * MIN;
    read(&mut e, C, T, 70., Some(at));
    for level in [30, 15, 5] {
        let now = at - i64::from(level) * MIN;
        assert!(e.tick(now - MIN).is_empty());
        assert!(e.tick(now).is_empty());
        assert_eq!(take(&mut e, now), vec![Kind::Before(level)]);
    }
    assert!(e.tick(at).is_empty());
    let mut e = Engine::default();
    e.configure(&rules, &Pause::Off, T);
    read(&mut e, C, T, 70., Some(at));
    e.tick(T + MIN);
    read(&mut e, C, T + MIN + 10, 70., Some(at + 7 * MIN));
    assert!(take(&mut e, T + MIN + 10).is_empty());
    e.suspend(at);
    assert!(take(&mut e, at).is_empty());
    let mut e = Engine::default();
    e.configure(&rules, &Pause::Off, T);
    read(&mut e, C, T, 70., Some(at));
    e.tick(at - 4 * MIN);
    assert_eq!(take(&mut e, at - 4 * MIN), vec![Kind::Before(5)]);
}

#[test]
fn missing_reset_stale_failed_and_conflicting_reads() {
    let mut e = Engine::default();
    read(&mut e, C, T, 35., None);
    e.observe(
        C,
        Origin::CodexRollout,
        None,
        T + MIN,
        &[window(8., None)],
        T,
    );
    read(&mut e, C, T + MIN, 8., None);
    assert!(take(&mut e, T + MIN).is_empty());
    read(&mut e, C, T + 2 * MIN, 4., None);
    e.interrupt(C);
    assert!(take(&mut e, T + 2 * MIN).is_empty());
    read(&mut e, C, T + 3 * MIN, 35., None);
    read(&mut e, C, T + 4 * MIN, 3., None);
    assert!(take(&mut e, T + 4 * MIN).is_empty());
    let mut e = Engine::default();
    read(&mut e, C, T, 35., None);
    read(&mut e, C, T, 15., None);
    read(&mut e, C, T + MIN, 9., None);
    assert!(take(&mut e, T + MIN).is_empty());
    let mut e = Engine::default();
    read(&mut e, C, T, 35., None);
    read(&mut e, C, T + 31 * MIN, 8., None);
    assert!(take(&mut e, T + 31 * MIN).is_empty());
    e.observe(
        C,
        Origin::CodexRollout,
        None,
        T + 32 * MIN,
        &[window(3., None)],
        T + 92 * MIN + 1,
    );
    assert!(take(&mut e, T + 92 * MIN + 1).is_empty());
}

#[test]
fn overrides_are_fieldwise_and_explicit_empty_arrays_disable() {
    let mut rules: Rules = serde_json::from_value(serde_json::json!({
        "defaults":{"low":[30,20,10,5],"before":[30],"reset":true},
        "overrides":[
            {"scope":{"source":"antigravity","modelKey":"Gemini","period":{"kind":"sevenDay","minutes":10080}},"rule":{"low":[]}},
            {"scope":{"source":"antigravity","modelKey":"Gemini"},"rule":{"before":[15,5]}},
            {"scope":{"source":"antigravity"},"rule":{"reset":false,"low":[11]}},
            {"scope":{"source":"codex","modelKey":"","period":{"kind":"sevenDay","minutes":10080}},"rule":{"low":[19]}}
        ]
    })).unwrap();
    assert!(rules.validate());
    let week = Period {
        kind: WindowKind::SevenDay,
        minutes: 10080,
    };
    assert_eq!(rules.resolve(C, "", week).low, vec![19]);
    assert_eq!(
        rules.resolve(A, "Gemini", week),
        Rule {
            low: vec![],
            before: vec![15, 5],
            reset: false
        }
    );
    rules.overrides.remove(0);
    assert_eq!(rules.resolve(A, "Gemini", week).low, vec![11]);
    assert_eq!(rules.resolve(A, "Claude/GPT", week).before, vec![30]);
    rules.overrides.push(rules.overrides[0].clone());
    assert!(!rules.validate());
}

#[test]
fn three_second_merge_keeps_first_deadline_and_other_sources_when_one_rule_changes() {
    let mut e = Engine::default();
    for id in [C, A, H] {
        read(&mut e, id, T, 35., None);
    }
    read(&mut e, C, T + 1, 26., None);
    read(&mut e, A, T + 1000, 8., None);
    read(&mut e, H, T + 1700, 4., None);
    read(&mut e, C, T + 2000, 17., None);
    let mut rules = Rules::default();
    rules.overrides.push(Override {
        scope: Scope {
            source: A,
            model_key: None,
            period: None,
        },
        rule: Fields {
            low: Some(vec![]),
            ..Default::default()
        },
    });
    e.configure(&rules, &Pause::Off, T + 2600);
    assert!(e.tick(T + 3000).is_empty());
    let sent = e.tick(T + 3001);
    assert_eq!(
        sent.iter().map(|n| (n.source, n.kind)).collect::<Vec<_>>(),
        vec![(H, Kind::Low(5)), (C, Kind::Low(20))]
    );
    assert!(e.tick(T + 5000).is_empty());
}

#[test]
fn pause_consumes_levels_cancels_pending_and_only_new_crossings_survive() {
    for pause in [
        Pause::Manual,
        Pause::Until {
            until_ms: T + 2 * MIN,
        },
    ] {
        let mut e = Engine::default();
        read(&mut e, C, T, 35., None);
        read(&mut e, C, T + 100, 25., None);
        e.configure(&Rules::default(), &pause, T + 200);
        assert!(e.tick(T + 4000).is_empty());
        read(&mut e, C, T + MIN, 8., None);
        if pause == Pause::Manual {
            e.configure(&Rules::default(), &Pause::Off, T + 2 * MIN);
        }
        assert!(e.tick(T + 2 * MIN).is_empty());
        read(&mut e, C, T + 3 * MIN, 4., None);
        assert_eq!(take(&mut e, T + 3 * MIN), vec![Kind::Low(5)]);
    }
}

#[test]
fn delayed_reads_and_paused_reset_do_not_replay() {
    let mut e = Engine::default();
    let at = T + MIN;
    let pause = Pause::Until { until_ms: at + 100 };
    e.configure(&Rules::default(), &pause, T);
    read(&mut e, C, T, 35., Some(at));
    read(&mut e, H, T, 35., None);
    read(&mut e, C, at + 200, 99., Some(at + WEEK));
    e.observe(
        H,
        Origin::ClaudeDesktopCache,
        None,
        T + 100,
        &[window(8., None)],
        at + 200,
    );
    assert!(take(&mut e, at + 200).is_empty());
    read(&mut e, H, at + 4000, 4., None);
    assert_eq!(take(&mut e, at + 4000), vec![Kind::Low(5)]);
    read(&mut e, C, at + 8000, 30., Some(at + WEEK));
    assert!(e.tick(at + 7000).is_empty());
    assert!(take(&mut e, at + 9000).is_empty());
}
