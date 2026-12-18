use super::{db::Store, *};
use agentcd_core::QuotaWindow;
use rusqlite::{params, Connection};
use std::fs;
use tempfile::TempDir;

const FILE: &str = "history.sqlite3";
const MINUTE: i64 = 60_000;
const DAY: i64 = 1440 * MINUTE;
const MARKER: &str = "test-only-secret-free-marker";

fn sandbox() -> (TempDir, PathBuf) {
    let owner = tempfile::tempdir().unwrap();
    let dir = owner.path().canonicalize().unwrap().join("AgentCD");
    (owner, dir)
}

fn enabled() -> Settings {
    Settings {
        history_enabled: true,
        ..Default::default()
    }
}

fn snapshot(source: SourceId, t: i64, u: f64) -> Snapshot {
    let name = if source == SourceId::Antigravity {
        Some("Gemini".into())
    } else {
        None
    };
    Snapshot {
        source,
        origin: match source {
            SourceId::Codex => Origin::CodexRollout,
            SourceId::Claude => Origin::ClaudeDesktopCache,
            SourceId::Antigravity => Origin::AgyServer,
        },
        observed_ms: t,
        plan: Some(MARKER.into()),
        windows: vec![QuotaWindow {
            kind: WindowKind::SevenDay,
            name,
            minutes: Some(10_080),
            used_percent: u,
            resets_at_ms: Some(t + DAY),
            reset_estimated: false,
        }],
    }
}

fn source_state(s: &Snapshot) -> SourceState {
    SourceState {
        id: s.source,
        enabled: true,
        status: Status::Ok,
        running: true,
        refreshing: false,
        plan: s.plan.clone(),
        origin: Some(s.origin),
        observed_ms: Some(s.observed_ms),
        error: None,
        windows: s.windows.clone(),
    }
}

fn get(history: &History, s: &Snapshot) -> HistoryResult {
    let insights = history.insights(source_state(s)).unwrap();
    history
        .query(HistoryQuery {
            key: insights.series[0].clone(),
            days: 30,
            date: None,
        })
        .unwrap()
}

fn install(dir: &std::path::Path) -> History {
    drop(Store::open(dir, true, now_ms() - DAY, 30).unwrap());
    History::start_at(Some(dir.to_owned()), &enabled(), |_| {}, now_ms() - DAY)
}

#[test]
fn opt_in_no_backfill_and_no_disk_when_disabled() {
    let (_owner, dir) = sandbox();
    let history = History::start(Some(dir.clone()), &Settings::default(), |_| {});
    let old = snapshot(SourceId::Codex, now_ms() - MINUTE, 20.);
    history.observe(&old, old.observed_ms);
    let info = history.insights(source_state(&old)).unwrap();
    assert!(info.available && info.items[0].ratio.is_some());
    assert_eq!(info.items[0].forecast.reason, Some(Reason::HistoryOff));
    assert!(get(&history, &old).points.is_empty());
    assert_eq!(history.clear(ClearTarget::All).unwrap().deleted, 0);
    assert!(!dir.exists());
    history.configure(&enabled()).unwrap();
    history.observe(&old, old.observed_ms);
    assert!(get(&history, &old).points.is_empty());
    history.shutdown();
    history.shutdown();
    assert!(dir.join(FILE).exists());
}

#[test]
fn review_restart_after_setting_was_enabled_but_before_sqlite_was_updated() {
    for full_pause in [true, false] {
        let (_owner, dir) = sandbox();
        let history = install(&dir);
        let mut paused = enabled();
        if full_pause {
            paused.history_enabled = false;
        } else {
            paused.sources.claude = false;
        }
        history.configure(&paused).unwrap();
        history.shutdown();
        let rows: i64 = Connection::open(dir.join(FILE))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM recording_boundary", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, if full_pause { 0 } else { 2 });

        // The on-disk settings changed back, but the worker never saw Configure.
        let live = History::start(Some(dir.clone()), &enabled(), |_| {});
        let old = snapshot(SourceId::Claude, now_ms() - MINUTE, 41.);
        live.observe(&old, now_ms());
        assert!(get(&live, &old).points.is_empty());
        live.shutdown();
    }
}

#[test]
fn review_interrupted_creation_leaves_no_partial_database() {
    let (_owner, dir) = sandbox();
    // Reject the boundary inside the creation transaction.
    assert!(Store::open(&dir, true, 0, 30).is_err());
    assert!(!dir.join(FILE).exists());
    assert!(Store::open(&dir, true, now_ms(), 30).unwrap().is_some());
}

#[test]
fn review_refresh_recovers_after_lock_without_replaying_old_points() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - 10 * MINUTE;
    let mut s = snapshot(SourceId::Codex, t, 10.);
    history.observe(&s, t);
    assert_eq!(get(&history, &s).points.len(), 1);
    let external = Connection::open(dir.join(FILE)).unwrap();
    external.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(history.clear(ClearTarget::All).is_err());
    external.execute_batch("ROLLBACK").unwrap();
    assert!(history.insights(source_state(&s)).unwrap().available);
    s.observed_ms += MINUTE;
    history.observe(&s, now_ms());
    assert_eq!(get(&history, &s).points.len(), 1);
    history.shutdown();
}

#[test]
fn review_plan_and_origin_changes_rebase_even_with_the_same_reset() {
    for change in ["plan", "origin", "interruption"] {
        let (_owner, dir) = sandbox();
        let history = install(&dir);
        let t = (now_ms() - MINUTE) / 1000 * 1000;
        let mut s = snapshot(SourceId::Claude, t, 60.);
        s.plan = Some("Plus".into());
        history.observe(&s, t);
        history.interrupt(SourceId::Claude);
        match change {
            "plan" => s.plan = Some("Pro".into()),
            "origin" => s.origin = Origin::ClaudeCodeCache,
            _ => {}
        }
        for (at, u) in [(t + 100, 10.), (t + 200, 20.)] {
            s.observed_ms = at;
            s.windows[0].used_percent = u;
            history.observe(&s, at);
        }
        let report = get(&history, &s);
        let day = report
            .days
            .iter()
            .find(|d| d.last_ms == Some(t + 200))
            .unwrap();
        assert_eq!(day.delta, (change != "interruption").then_some(10.));
        history.shutdown();
        let flag: i64 = Connection::open(dir.join(FILE))
            .unwrap()
            .query_row(
                "SELECT break_before FROM sample WHERE observed_ms=?1",
                [t + 100],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(flag, if change == "interruption" { 1 } else { 2 });
    }
}

#[test]
fn review_out_of_order_input_cannot_create_a_one_minute_spike() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - 5 * MINUTE;
    let mut s = snapshot(SourceId::Codex, t, 40.);
    for (i, (at, u)) in [(t, 40.), (t - 5 * MINUTE, 55.), (t + MINUTE, 60.)]
        .into_iter()
        .enumerate()
    {
        s.observed_ms = at;
        s.windows[0].used_percent = u;
        history.observe(&s, t + i as i64 * MINUTE);
    }
    let report = get(&history, &s);
    assert_eq!(report.points.len(), 2);
    assert!(report.points[1].break_before);
    assert!(report.days.iter().all(|day| day.delta.is_none()));
    history.shutdown();
}

#[test]
fn review_same_second_interruption_and_replayed_point_break_the_segment() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = (now_ms() - MINUTE) / 1000 * 1000;
    let mut s = snapshot(SourceId::Claude, t, 15.);
    for (at, used) in [(t - 20 * MINUTE, 5.), (t - 10 * MINUTE, 10.), (t, 15.)] {
        s.observed_ms = at;
        s.windows[0].used_percent = used;
        history.observe(&s, at);
    }
    let prior = history.insights(source_state(&s)).unwrap();
    assert!(prior.items[0].forecast.rate_per_hour.is_some());
    history.interrupt(SourceId::Claude);
    history.observe(&s, t + 100);
    let recovered = history.insights(source_state(&s)).unwrap();
    assert_eq!(
        recovered.items[0].forecast.reason,
        Some(Reason::Interrupted)
    );
    s.observed_ms = t + 500;
    s.windows[0].used_percent = 17.;
    history.observe(&s, t + 500);
    let report = get(&history, &s);
    assert_eq!(report.points.len(), 4);
    assert!(report.points[3].break_before);
    history.shutdown();
}

#[test]
fn review_reenabling_a_source_works_when_storage_is_locked_or_corrupt() {
    for locked in [true, false] {
        let (_owner, dir) = sandbox();
        let mut off = enabled();
        off.sources.claude = false;
        fs::create_dir_all(&dir).unwrap();
        if !locked {
            fs::write(dir.join(FILE), b"invalid").unwrap();
        }
        let history = History::start(Some(dir.clone()), &off, |_| {});
        let s = snapshot(SourceId::Claude, now_ms() - MINUTE, 20.);
        let _ = history.insights(source_state(&s)).unwrap();
        let owner = locked.then(|| {
            let external = Connection::open(dir.join(FILE)).unwrap();
            external.execute_batch("BEGIN EXCLUSIVE").unwrap();
            external
        });
        history.configure(&enabled()).unwrap();
        let info = history.insights(source_state(&s)).unwrap();
        assert!(!info.available && !info.incompatible);
        assert!(info.items[0].ratio.is_some());
        assert_eq!(info.items[0].forecast.reason, Some(Reason::Storage));
        drop(owner);
        history.shutdown();
    }
}

#[test]
fn review_unwritable_pause_never_replays_a_cache_on_recovery() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let old = snapshot(SourceId::Claude, now_ms() - 15 * MINUTE, 20.);
    let _ = history.insights(source_state(&old)).unwrap();
    let external = Connection::open(dir.join(FILE)).unwrap();
    external.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut paused = enabled();
    paused.sources.claude = false;
    history.configure(&paused).unwrap();
    history.configure(&enabled()).unwrap();
    assert!(!history.insights(source_state(&old)).unwrap().available);
    history.shutdown();
    external.execute_batch("ROLLBACK").unwrap();
    let live = History::start_at(Some(dir), &enabled(), |_| {}, now_ms() - 10 * MINUTE);
    live.observe(&old, now_ms());
    let fresh = snapshot(SourceId::Claude, now_ms() - MINUTE, 50.);
    live.observe(&fresh, fresh.observed_ms);
    let report = get(&live, &fresh);
    assert_eq!(report.points.len(), 1);
    assert_eq!(report.points[0].observed_ms, fresh.observed_ms);
    assert!(report.points[0].break_before);
    live.shutdown();
}

#[test]
fn review_newer_schema_has_a_distinct_error_and_no_writes() {
    let (_owner, dir) = sandbox();
    drop(Store::open(&dir, true, now_ms() - DAY, 30).unwrap());
    let file = dir.join(FILE);
    Connection::open(&file)
        .unwrap()
        .pragma_update(None, "user_version", 2)
        .unwrap();
    let original = fs::read(&file).unwrap();
    let history = History::start(Some(dir), &enabled(), |_| {});
    let s = snapshot(SourceId::Claude, now_ms() - MINUTE, 20.);
    let info = history.insights(source_state(&s)).unwrap();
    assert!(!info.available && info.items[0].ratio.is_some());
    assert_eq!(serde_json::to_value(info).unwrap()["incompatible"], true);
    history.shutdown();
    assert_eq!(original, fs::read(&file).unwrap());
}

#[test]
fn review_each_local_days_last_observation_survives_chart_reduction() {
    let (_owner, dir) = sandbox();
    let now = now_ms();
    let start = calendar_start(&Local, now, 2).unwrap() - 1001 * MINUTE;
    drop(Store::open(&dir, true, start - 1, 30).unwrap());
    let conn = Connection::open(dir.join(FILE)).unwrap();
    conn.execute(
        "WITH RECURSIVE samples(i) AS (SELECT 0 UNION ALL SELECT i+1 FROM samples WHERE i<1799)
        INSERT INTO sample SELECT 'codex','','sevenDay',10080,?1+i*60000,i/100.0,?2,0 FROM samples",
        params![start, start + 7 * DAY],
    )
    .unwrap();
    drop(conn);
    let history = History::start(Some(dir), &enabled(), |_| {});
    let result = get(&history, &snapshot(SourceId::Codex, now, 20.));
    let last = start + 1000 * MINUTE;
    assert!(result.days.iter().any(|day| day.last_ms == Some(last)));
    assert!(result.points.iter().any(|point| point.observed_ms == last
        && point.remaining == 90.
        && point.resets_at_ms == Some(start + 7 * DAY)));
    history.shutdown();
}

#[test]
fn ordered_delivery_clear_in_flight_and_restart() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - 10 * MINUTE;
    let a = snapshot(SourceId::Claude, t, 10.);
    let b = snapshot(SourceId::Codex, t, 10.);
    history.observe(&a, t);
    history.observe(&b, t);
    for _ in 0..100 {
        history.observe(&a, t);
    }
    let original = get(&history, &a);
    assert_eq!(original.points.len(), 1);
    assert_eq!(get(&history, &b).points.len(), 1);
    let cleared = history.clear(ClearTarget::Claude).unwrap();
    assert_eq!(cleared.deleted, 1);
    assert!(cleared.version > original.version);
    let stale = snapshot(SourceId::Claude, t + MINUTE, 30.);
    history.observe(&stale, t);
    assert!(get(&history, &a).points.is_empty());
    assert_eq!(get(&history, &b).points.len(), 1);
    history.shutdown();
    let reopened = History::start(Some(dir.clone()), &enabled(), |_| {});
    reopened.observe(&a, now_ms());
    assert!(get(&reopened, &a).points.is_empty());
    assert_eq!(reopened.clear(ClearTarget::All).unwrap().deleted, 1);
    assert!(get(&reopened, &b).points.is_empty());
    reopened.shutdown();
    let bytes = fs::read(dir.join(FILE)).unwrap();
    assert!(!bytes.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()));
    let data = Connection::open(dir.join(FILE)).unwrap();
    assert_eq!(
        data.query_row("SELECT COUNT(*) FROM sample", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(
        data.query_row("SELECT COUNT(*) FROM recording_boundary", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert!(!dir.join("history.sqlite3-wal").exists());
}

#[test]
fn atomic_source_breaks_and_persisted_pause() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - 50 * MINUTE;
    let mut s = snapshot(SourceId::Claude, t, 20.);
    for i in 0..6 {
        s.observed_ms = t + i * 5 * MINUTE;
        s.windows[0].used_percent += 1.;
        match i {
            2 => history.interrupt(SourceId::Claude),
            3 => s.origin = Origin::ClaudeCodeCache,
            4 => s.plan = Some("different".into()),
            _ => {}
        }
        history.observe(&s, s.observed_ms);
    }
    let report = get(&history, &s);
    let breaks: Vec<_> = report.points.iter().map(|p| p.break_before).collect();
    assert_eq!(breaks, [true, false, true, true, true, false]);
    let mut cfg = enabled();
    cfg.sources.claude = false;
    history.configure(&cfg).unwrap();
    cfg.sources.claude = true;
    history.configure(&cfg).unwrap();
    s.observed_ms += MINUTE;
    history.observe(&s, s.observed_ms);
    history.configure(&Settings::default()).unwrap();
    assert_eq!(get(&history, &s).points.len(), 6);
    assert_eq!(
        history.insights(source_state(&s)).unwrap().items[0]
            .forecast
            .reason,
        Some(Reason::HistoryOff)
    );
    history.shutdown();
    let bytes = fs::read(dir.join(FILE)).unwrap();
    assert!(!bytes.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()));
}

#[test]
fn known_series_only_finite_queries_and_dates() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - MINUTE;
    let mut s = snapshot(SourceId::Codex, t, 4.);
    let mut unknown = s.windows[0].clone();
    unknown.name = Some(MARKER.into());
    s.windows.push(unknown);
    history.observe(&s, t);
    let info = history.insights(source_state(&s)).unwrap();
    assert_eq!(info.series.len(), 1);
    assert_eq!(info.items[1].reason, Some(Reason::UnknownModel));
    assert!(!serde_json::to_string(&info).unwrap().contains(MARKER));
    let key = info.series[0].clone();
    for days in [7, 14, 30] {
        let range = history
            .query(HistoryQuery {
                key: key.clone(),
                days,
                date: None,
            })
            .unwrap();
        assert_eq!(range.days.len(), days as usize);
        let date = range.days.last().unwrap().date.clone();
        let single = history
            .query(HistoryQuery {
                key: key.clone(),
                days,
                date: Some(date.clone()),
            })
            .unwrap();
        assert_eq!(single.selected.unwrap().date, date);
    }
    for query in [
        HistoryQuery {
            key: key.clone(),
            days: 8,
            date: None,
        },
        HistoryQuery {
            key: key.clone(),
            days: 7,
            date: Some("2024-02-31".into()),
        },
        HistoryQuery {
            key: SeriesKey {
                minutes: 300,
                kind: WindowKind::FiveHour,
                ..key
            },
            days: 7,
            date: None,
        },
    ] {
        assert!(matches!(history.query(query),Err(e) if e==INVALID));
    }
    assert!(serde_json::from_str::<HistoryQuery>(r#"{"key":{"source":"claude","kind":"modelWeek","modelKey":"Fable","minutes":10080},"days":7,"file":"extra"}"#).is_err());
    assert!(serde_json::from_str::<ClearTarget>("null").is_err());
    assert!(serde_json::from_str::<ClearTarget>(r#""other""#).is_err());
    history.shutdown();
    let bytes = fs::read(dir.join(FILE)).unwrap();
    assert!(!bytes.windows(MARKER.len()).any(|w| w == MARKER.as_bytes()));
}

#[test]
fn cutoff_follows_local_calendar_even_when_paused() {
    let (_owner, dir) = sandbox();
    let now = now_ms();
    let at = calendar_start(&Local, now, 7).unwrap();
    let mut store = Store::open(&dir, true, now - 20 * DAY, 30)
        .unwrap()
        .unwrap();
    let mut state = Continuity::default();
    let s = snapshot(SourceId::Codex, at, 20.);
    let key = SeriesKey::for_window(s.source, &s.windows[0]).unwrap();
    for t in [at - 1, at, now] {
        store
            .record(
                Observation::project(&snapshot(SourceId::Codex, t, 20.), t, t),
                &mut state,
            )
            .unwrap();
    }
    drop(store);
    let history = History::start(Some(dir.clone()), &Settings::default(), |_| {});
    assert_eq!(get(&history, &s).points.len(), 3);
    let next = Settings {
        history_days: 7,
        ..Default::default()
    };
    history.configure(&next).unwrap();
    assert_eq!(get(&history, &s).points.len(), 2);
    history.shutdown();
    let mut store = Store::open(&dir, false, now, 7).unwrap().unwrap();
    assert!(store.prune(now + DAY + 2 * 60 * MINUTE, 7).unwrap());
    let line = store.timeline(&key, now + 2 * DAY).unwrap();
    assert_eq!(trend(&line, 0, &[]).len(), 1);
    drop(store);
    let store = Store::open(&dir, false, now + 10 * DAY, 7)
        .unwrap()
        .unwrap();
    assert!(store.empty(&SourceId::ALL).unwrap());
}

#[test]
fn failure_preserves_foreign_and_future_files_and_avoids_fallback() {
    let (_owner, dir) = sandbox();
    let s = snapshot(SourceId::Codex, now_ms() - MINUTE, 10.);
    let disabled = History::start(None, &enabled(), |_| {});
    let insights = disabled.insights(source_state(&s)).unwrap();
    assert!(!insights.available);
    assert!(insights.items[0].ratio.is_some());
    assert_eq!(insights.items[0].forecast.reason, Some(Reason::Storage));
    assert!(disabled.clear(ClearTarget::All).is_err());
    disabled.configure(&Settings::default()).unwrap();
    disabled.shutdown();
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join(FILE);
    fs::write(&file, b"not a database").unwrap();
    assert!(Store::open(&dir, true, now_ms(), 30).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"not a database");
    let (_other, other) = sandbox();
    drop(Store::open(&other, true, now_ms(), 30).unwrap());
    let f = other.join(FILE);
    let db = Connection::open(&f).unwrap();
    db.pragma_update(None, "user_version", 9).unwrap();
    drop(db);
    let before = fs::read(&f).unwrap();
    assert!(Store::open(&other, true, now_ms(), 30).is_err());
    assert_eq!(before, fs::read(&f).unwrap());
    assert!(Store::open(&other.join("unexpected"), true, now_ms(), 30).is_err());
}

#[test]
fn lock_failure_and_transaction_rollback() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - MINUTE;
    let s = snapshot(SourceId::Codex, t, 15.);
    history.observe(&s, t);
    assert_eq!(get(&history, &s).points.len(), 1);
    let external = Connection::open(dir.join(FILE)).unwrap();
    external
        .execute_batch("BEGIN EXCLUSIVE; DELETE FROM sample")
        .unwrap();
    let failed = history.clear(ClearTarget::All);
    assert!(matches!(failed,Err(e) if e==UNAVAILABLE));
    external.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        external
            .query_row("SELECT COUNT(*) FROM sample", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    history.shutdown();
}

#[test]
fn refuses_linked_database() {
    let (_owner, dir) = sandbox();
    drop(Store::open(&dir, true, now_ms(), 30).unwrap());
    let link = dir.join("copy");
    fs::hard_link(dir.join(FILE), &link).unwrap();
    let before = fs::read(&link).unwrap();
    assert!(Store::open(&dir, true, now_ms(), 30).is_err());
    assert_eq!(before, fs::read(&link).unwrap());
}

#[test]
fn disk_full_rolls_back_the_entire_write() {
    let (_owner, dir) = sandbox();
    let mut store = Store::open(&dir, true, now_ms() - DAY, 30)
        .unwrap()
        .unwrap();
    let mut state = Continuity::default();
    let base = now_ms() - 10 * MINUTE;
    store.limit_pages();
    let mut accepted = 0;
    for i in 0..512 {
        let at = base + i;
        let s = snapshot(SourceId::Codex, at, 15.);
        match store.record(Observation::project(&s, at, at), &mut state) {
            Ok(true) => accepted += 1,
            Err(rusqlite::Error::SqliteFailure(err, _))
                if err.code == rusqlite::ErrorCode::DiskFull =>
            {
                break
            }
            _ => panic!("unexpected result"),
        }
    }
    assert!((1..512).contains(&accepted));
    drop(store);
    let db = Connection::open(dir.join(FILE)).unwrap();
    let rows: i64 = db
        .query_row("SELECT COUNT(*) FROM sample", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, accepted);
}

#[test]
fn saturated_queue_drops_without_joining_across_a_gap() {
    let (_owner, dir) = sandbox();
    drop(Store::open(&dir, true, now_ms() - DAY, 30).unwrap());
    let (notice, rx) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let history = History::start_at(
        Some(dir),
        &enabled(),
        move |version| {
            if version == 1 {
                notice.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        },
        now_ms() - DAY,
    );
    let t = now_ms() - 10 * MINUTE;
    let mut s = snapshot(SourceId::Codex, t, 10.);
    history.observe(&s, t);
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    for _ in 0..65 {
        history.observe(&s, t);
    }
    assert!(history.0.dropped[SourceId::Codex as usize].load(Ordering::Acquire));
    release.send(()).unwrap();
    let _ = history.insights(source_state(&s)).unwrap();
    s.observed_ms += MINUTE;
    s.windows[0].used_percent = 20.;
    history.observe(&s, s.observed_ms);
    let data = get(&history, &s);
    assert_eq!(data.points.len(), 2);
    assert!(data.points[1].break_before);
    history.shutdown();
}

#[test]
fn a_complete_reading_replaces_a_partial_point_without_splicing_it() {
    let (_owner, dir) = sandbox();
    let history = install(&dir);
    let t = now_ms() - 20 * MINUTE;
    let mut partial = snapshot(SourceId::Claude, t, 24.);
    partial.windows[0].resets_at_ms = None;
    history.observe(&partial, t);
    let full = snapshot(SourceId::Claude, t, 27.);
    history.observe(&full, t);
    history.observe(&partial, t);
    let report = get(&history, &full);
    assert_eq!(report.points.len(), 1);
    assert_eq!(report.points[0].remaining, 73.);
    assert_eq!(report.points[0].resets_at_ms, Some(t + DAY));
    assert!(report.points[0].break_before);
    history.shutdown();
}

#[test]
fn backlog_never_bridges_lost_observations() {
    let (_owner, dir) = sandbox();
    let mut store = Store::open(&dir, true, now_ms() - DAY, 30)
        .unwrap()
        .unwrap();
    let t = now_ms() - 10 * MINUTE;
    let mut state = Continuity::default();
    let mut s = snapshot(SourceId::Codex, t, 20.);
    let key = SeriesKey::for_window(s.source, &s.windows[0]).unwrap();
    store
        .record(Observation::project(&s, t, t), &mut state)
        .unwrap();
    s.windows[0].used_percent = 25.;
    store
        .record(Observation::project(&s, t, t), &mut state)
        .unwrap();
    s.observed_ms += MINUTE;
    store
        .record(Observation::project(&s, t, t + MINUTE), &mut state)
        .unwrap();
    let line = store.timeline(&key, now_ms()).unwrap();
    assert!(trend(&line, 0, &[])[1].break_before);
    let old_start = s.observed_ms;
    store.clear(&SourceId::ALL, t + 2 * MINUTE).unwrap();
    s.observed_ms = t + 3 * MINUTE;
    assert!(!store
        .record(
            Observation::project(&s, old_start, s.observed_ms),
            &mut state
        )
        .unwrap());
    assert!(store.empty(&SourceId::ALL).unwrap());
}

#[test]
fn month_of_three_sources() {
    let (_owner, dir) = sandbox();
    let now = now_ms();
    let start = calendar_start(&Local, now, 30).unwrap();
    drop(Store::open(&dir, true, start - 1, 30).unwrap());
    let mut conn = Connection::open(dir.join(FILE)).unwrap();
    let tx = conn.transaction().unwrap();
    for (source, model, step) in [
        ("codex", "", 30_000_i64),
        ("claude", "", MINUTE),
        ("antigravity", "Gemini", 5 * MINUTE),
    ] {
        tx.execute("WITH RECURSIVE samples(t) AS (SELECT ?1 UNION ALL SELECT t+?2 FROM samples WHERE t+?2<=?3)
            INSERT INTO sample SELECT ?4,?5,'sevenDay',10080,t,((t-?1)%604800000)/6048000.0,
                t+604800000-((t-?1)%604800000),0 FROM samples",
            params![start,step,now,source,model]).unwrap();
    }
    tx.commit().unwrap();
    let total: i64 = conn
        .query_row("SELECT COUNT(*) FROM sample", [], |r| r.get(0))
        .unwrap();
    drop(conn);
    let history = History::start(Some(dir.clone()), &enabled(), |_| {});
    let started = std::time::Instant::now();
    for source in SourceId::ALL {
        let data = get(&history, &snapshot(source, now, 20.));
        assert_eq!(data.days.len(), 30);
        assert!(data.points.len() <= 2500);
        assert!(data.habits.days >= 29);
    }
    let elapsed = started.elapsed();
    let s = snapshot(SourceId::Antigravity, now, 20.);
    let key = SeriesKey::for_window(s.source, &s.windows[0]).unwrap();
    let cached = std::time::Instant::now();
    let query = HistoryQuery {
        key,
        days: 30,
        date: None,
    };
    let result = history.query(query).unwrap();
    assert_eq!(result.days.len(), 30);
    eprintln!(
        "Generated test database: {} rows, {} bytes, 3 source queries in {:?}, repeated chart in {:?}",
        total,
        fs::metadata(dir.join(FILE)).unwrap().len(),
        elapsed,
        cached.elapsed()
    );
    history.shutdown();
}
