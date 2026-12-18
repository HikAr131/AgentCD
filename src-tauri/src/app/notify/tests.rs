use super::*;
use crate::app::{
    monitor::{ErrorInfo, ErrorKind, Status},
    settings::Language,
};
use agentcd_core::{alerts::Pause, Origin, WindowKind};

const T: i64 = 1_800_000_000_000;

fn source(now: i64, used: f64) -> SourceState {
    SourceState {
        id: SourceId::Codex,
        enabled: true,
        status: Status::Ok,
        running: true,
        refreshing: false,
        plan: None,
        origin: Some(Origin::CodexRollout),
        observed_ms: Some(now),
        error: None,
        windows: vec![QuotaWindow {
            kind: WindowKind::SevenDay,
            name: None,
            minutes: Some(10080),
            used_percent: used,
            resets_at_ms: Some(T + 3_600_000),
            reset_estimated: false,
        }],
    }
}

#[test]
fn only_fully_available_or_empty_quotas_use_endpoints() {
    for (used, expected) in [(0., 100), (0.2, 99), (99.8, 1), (100., 0), (38.6, 61)] {
        assert_eq!(remaining_percent(&source(T, used).windows[0]), expected);
    }
}

#[test]
fn rejects_retained_or_interrupted_reads_and_rechecks_pause() {
    let mut settings = Settings::default();
    let mut n = Notifier::default();
    n.observe(&source(T, 65.), &settings, T);
    let mut stale = source(T + 1000, 92.);
    stale.error = Some(ErrorInfo {
        kind: ErrorKind::Unknown,
        code: "io".into(),
    });
    n.observe(&stale, &settings, T + 1000);
    n.observe(&source(T + 2000, 92.), &settings, T + 2000);
    assert!(n.ready(&settings, T + 5000).is_none());
    n.observe(&source(T + 5100, 96.), &settings, T + 5100);
    settings.pause = Pause::Manual;
    assert!(n.ready(&settings, T + 8100).is_none());
    settings.pause = Pause::Off;
    assert!(n.ready(&settings, T + 9100).is_none());
}

#[test]
fn timer_suspension_drops_a_waiting_batch_without_replay() {
    let settings = Settings::default();
    let mut n = Notifier::default();
    n.observe(&source(T, 65.), &settings, T);
    n.observe(&source(T + 1000, 92.), &settings, T + 1000);
    assert!(n.ready(&settings, T + 60_000).is_none());
    assert!(n.ready(&settings, T + 61_000).is_none());
}

#[test]
fn a_merged_toast_is_localized_bounded_and_only_removed_once() {
    let mut n = Notifier::default();
    let mut settings = Settings::default();
    n.observe(&source(T, 65.), &settings, T);
    n.observe(&source(T + 1, 92.), &settings, T + 1);
    let (_, body) = n.ready(&settings, T + 3001).unwrap();
    assert!(body.contains("Codex · 每周 — 剩余 8%（10% 提醒）"));
    assert!(n.ready(&settings, T + 4000).is_none());
    settings.language = Language::En;
    let mut window = source(T, 92.).windows[0].clone();
    window.name = Some("Gemini Argon".to_owned());
    let event = Notice {
        source: SourceId::Antigravity,
        window,
        kind: Kind::Low(10),
    };
    let (_, body) = format_batch(&vec![event; 128], &settings, T).unwrap();
    assert!(body.starts_with("Antigravity · Gemini Argon weekly — 8% left (10% alert)"));
    assert!(body.contains("more"));
    assert!(body.encode_utf16().count() <= MAX_BODY);
}
