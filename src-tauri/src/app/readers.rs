//! Adapters from the `agentcd-core` readers to the monitor's `SourceReader`, with each source's
//! cadence (PLAN 4.2).
use crate::app::{
    agy_schedule::{AgySchedule, Trigger},
    monitor::{ErrorInfo, ErrorKind, Outcome, PollContext, SourceReader},
};
use agentcd_core::{
    antigravity, claude_code, plan, process, CacheFingerprint, ClaudeCodeReader,
    ClaudeDesktopReader, CodexReader, OwnPids, Paths, ReadError, ReadResult, ScanMode, Snapshot,
    SourceId, WeeklyAnchor,
};
use std::time::{Duration, Instant};

const CODEX_TICK: Duration = Duration::from_secs(30);
const CLAUDE_TICK: Duration = Duration::from_secs(60);
const CLAUDE_FULL_SCAN: Duration = Duration::from_secs(600);
const AGY_TICK: Duration = Duration::from_secs(30);

fn failure(error: &ReadError) -> ErrorInfo {
    let kind = match error.kind().key() {
        "app" => ErrorKind::App,
        "environment" => ErrorKind::Environment,
        _ => ErrorKind::Unknown,
    };
    ErrorInfo {
        kind,
        code: error.code().to_string(),
    }
}

fn outcome(source: SourceId, result: ReadResult<Snapshot>, plan_hint: Option<String>) -> Outcome {
    match result {
        Ok(snapshot) => {
            let raw = snapshot.plan.or(plan_hint);
            Outcome::Found {
                retained_error: None,
                origin: snapshot.origin,
                observed_ms: snapshot.observed_ms,
                plan: raw
                    .as_deref()
                    .and_then(|raw| plan::display_plan(source, raw)),
                windows: snapshot.windows,
            }
        }
        Err(ReadError::NotInstalled) => Outcome::NotInstalled,
        Err(ReadError::NoData) => Outcome::NoData,
        Err(error) => Outcome::Failed(failure(&error)),
    }
}

// ---------------------------------------------------------------- Codex

struct Codex {
    reader: Option<CodexReader>,
}

impl SourceReader for Codex {
    fn source(&self) -> SourceId {
        SourceId::Codex
    }
    fn tick(&self) -> Duration {
        CODEX_TICK
    }
    fn poll(&mut self, context: PollContext) -> Outcome {
        let Some(reader) = self.reader.as_mut() else {
            return Outcome::NotInstalled;
        };
        outcome(SourceId::Codex, reader.read(context.forced), None)
    }
}

// ---------------------------------------------------------------- Claude

#[derive(Default)]
struct Claude {
    desktop: Option<ClaudeDesktopReader>,
    code: Option<ClaudeCodeReader>,
    last_fingerprint: Option<CacheFingerprint>,
    /// The Claude Code anchor the last Desktop read used.
    last_anchor: Option<WeeklyAnchor>,
    last_full: Option<Instant>,
    last_desktop: Option<ReadResult<Snapshot>>,
    /// The last values Desktop's cache gave, kept through a failed read so that an older
    /// Claude Code cache never stands in for newer Desktop values.
    last_good_desktop: Option<Snapshot>,
    /// `.claude.json` fingerprint and the plan read from it.
    plan_cache: Option<((i64, u64), Option<String>)>,
}

impl Claude {
    /// The desktop result to use this round: a failure falls back to the last good snapshot.
    fn desktop_for_round(
        &mut self,
        context: PollContext,
        retained_error: &mut Option<ErrorInfo>,
    ) -> Option<ReadResult<Snapshot>> {
        let result = self
            .read_desktop(context.forced)?
            .and_then(|s| current_claude(s, context.now_ms));
        self.last_good_desktop = self
            .last_good_desktop
            .take()
            .and_then(|s| current_claude(s, context.now_ms).ok());
        if let Err(e) = &result {
            if e.is_failure() && self.last_good_desktop.is_some() {
                *retained_error = Some(failure(e));
            }
        }
        Some(keep_good(result, &mut self.last_good_desktop))
    }

    fn plan_hint(&mut self) -> Option<String> {
        let reader = self.code.as_ref()?;
        let fingerprint = reader.fingerprint()?;
        if let Some((seen, plan)) = &self.plan_cache {
            if *seen == fingerprint {
                return plan.clone();
            }
        }
        let plan = claude_code::plan_hint(reader.path());
        self.plan_cache = Some((fingerprint, plan.clone()));
        plan
    }

    fn read_desktop(&mut self, forced: bool) -> Option<ReadResult<Snapshot>> {
        let anchor = self.code.as_ref().and_then(ClaudeCodeReader::weekly_anchor);
        let reader = self.desktop.as_mut()?;
        reader.set_weekly_anchor(anchor);
        let fingerprint = reader.fingerprint();
        let full_due = self
            .last_full
            .is_none_or(|at| at.elapsed() >= CLAUDE_FULL_SCAN);
        let changed = fingerprint != self.last_fingerprint || anchor != self.last_anchor;
        self.last_anchor = anchor;
        if !(forced || full_due || changed) && self.last_desktop.is_some() {
            return self.last_desktop.clone();
        }
        let mode = if forced || full_due {
            ScanMode::Full
        } else {
            ScanMode::Quick
        };
        if mode == ScanMode::Full {
            self.last_full = Some(Instant::now());
        }
        let result = reader.read(mode);
        // A write during the read must still wake the next poll.
        self.last_fingerprint = fingerprint;
        self.last_desktop = match &result {
            Err(e) if e.is_failure() => None,
            _ => Some(result.clone()),
        };
        Some(result)
    }
}

/// A failed read stands in with the last good snapshot; "nothing there" forgets it.
fn keep_good(
    result: ReadResult<Snapshot>,
    last_good: &mut Option<Snapshot>,
) -> ReadResult<Snapshot> {
    match result {
        Ok(snapshot) => {
            *last_good = Some(snapshot.clone());
            Ok(snapshot)
        }
        Err(error) if error.is_failure() => last_good.clone().ok_or(error),
        Err(error) => {
            *last_good = None;
            Err(error)
        }
    }
}

/// The newer of two results; a value beats an error, a failure beats "nothing there".
fn newer(a: Option<ReadResult<Snapshot>>, b: Option<ReadResult<Snapshot>>) -> ReadResult<Snapshot> {
    match (a, b) {
        (Some(Ok(x)), Some(Ok(y))) => {
            // A Desktop sample and a detailed CLI response can refer to the same second.
            let score = |s: &Snapshot| {
                (
                    s.observed_ms / 1000,
                    s.windows
                        .iter()
                        .filter(|w| w.resets_at_ms.is_some())
                        .count(),
                    s.windows.len(),
                    s.observed_ms,
                )
            };
            Ok(if score(&y) > score(&x) { y } else { x })
        }
        (Some(Ok(x)), _) | (_, Some(Ok(x))) => Ok(x),
        (Some(Err(x)), Some(Err(y))) => {
            if x.is_failure() {
                Err(x)
            } else if y.is_failure() || matches!(y, ReadError::NoData) {
                Err(y)
            } else {
                Err(x)
            }
        }
        (Some(Err(x)), None) | (None, Some(Err(x))) => Err(x),
        (None, None) => Err(ReadError::NotInstalled),
    }
}

// A snapshot at least one entire window old says nothing about its current quota.
// Recheck even cached reads, so an idle client can age out without any file writes.
fn current_claude(mut snapshot: Snapshot, now_ms: i64) -> ReadResult<Snapshot> {
    let age = now_ms.saturating_sub(snapshot.observed_ms);
    snapshot.windows.retain(|w| {
        w.minutes
            .is_some_and(|minutes| age < i64::from(minutes) * 60_000)
    });
    if snapshot.windows.is_empty() {
        return Err(ReadError::NoData);
    }
    Ok(snapshot)
}

impl SourceReader for Claude {
    fn source(&self) -> SourceId {
        SourceId::Claude
    }
    fn tick(&self) -> Duration {
        CLAUDE_TICK
    }
    fn poll(&mut self, context: PollContext) -> Outcome {
        // Claude Code first: its weekly reset anchors Desktop's plan history.
        let code = self.code.as_mut().map(|reader| reader.read(context.forced));
        let mut retained = None;
        let desktop = self.desktop_for_round(context, &mut retained);
        let code = code.map(|result| result.and_then(|s| current_claude(s, context.now_ms)));
        let hint = self.plan_hint();
        let mut result = outcome(SourceId::Claude, newer(desktop, code), hint);
        if let Outcome::Found {
            origin: agentcd_core::Origin::ClaudeDesktopCache,
            retained_error,
            ..
        } = &mut result
        {
            *retained_error = retained;
        }
        result
    }
}

// ---------------------------------------------------------------- Antigravity

struct Antigravity {
    paths: Paths,
    own: OwnPids,
    runner: Option<antigravity::AgyRunner>,
    schedule: AgySchedule,
    /// The plan the language server last named; agy's own report has none.
    plan: Option<String>,
}

impl Antigravity {
    fn trigger(context: PollContext) -> Trigger {
        Trigger {
            forced: context.forced,
            panel_opened: context.panel_opened,
            running: context.running,
            now_ms: context.now_ms,
        }
    }

    fn runner(&mut self) -> Option<&mut antigravity::AgyRunner> {
        if self
            .runner
            .as_ref()
            .is_none_or(|runner| !runner.binary().is_file())
        {
            self.runner = agentcd_core::paths::find_agy()
                .or_else(|| self.paths.agy_binary.clone())
                .filter(|path| path.is_file())
                .map(|binary| antigravity::AgyRunner::new(binary, self.own.clone()));
        }
        self.runner.as_mut()
    }
}

impl SourceReader for Antigravity {
    fn source(&self) -> SourceId {
        SourceId::Antigravity
    }
    fn tick(&self) -> Duration {
        AGY_TICK
    }
    fn is_slow(&self, context: PollContext) -> bool {
        self.schedule.due(Self::trigger(context))
    }
    fn poll(&mut self, context: PollContext) -> Outcome {
        if !self.schedule.due(Self::trigger(context)) {
            return Outcome::Unchanged;
        }
        let server = self
            .paths
            .gemini_home
            .as_deref()
            .map(antigravity::read_server)
            .unwrap_or(Ok(None));
        // A server that answers without any window gives nothing to show: ask agy itself.
        let result = match server {
            Ok(Some(snapshot)) if !snapshot.windows.is_empty() => Ok(snapshot),
            _ if !self
                .schedule
                .report_due(chrono::Utc::now().timestamp_millis()) =>
            {
                return Outcome::Unchanged;
            }
            _ => match self.runner() {
                Some(runner) => {
                    let result = runner.run();
                    self.schedule
                        .record_report(chrono::Utc::now().timestamp_millis());
                    result
                }
                None => Err(ReadError::NotInstalled),
            },
        };
        let now = chrono::Utc::now().timestamp_millis();
        let resets = match &result {
            Ok(snapshot) => snapshot
                .windows
                .iter()
                .filter_map(|window| window.resets_at_ms)
                .collect(),
            Err(_) => Vec::new(),
        };
        let success = !matches!(&result, Err(error) if error.is_failure());
        self.schedule.record(now, success, resets);
        if let Ok(Snapshot {
            plan: Some(plan), ..
        }) = &result
        {
            self.plan = Some(plan.clone());
        }
        outcome(SourceId::Antigravity, result, self.plan.clone())
    }
}

// ---------------------------------------------------------------- wiring

pub fn all(own: OwnPids) -> Vec<Box<dyn SourceReader>> {
    let paths = Paths::detect();
    vec![
        Box::new(Codex {
            reader: paths.codex_home.clone().map(CodexReader::new),
        }),
        Box::new(Claude {
            desktop: paths
                .claude_desktop_cache
                .clone()
                .map(ClaudeDesktopReader::new),
            code: paths.claude_code_config.clone().map(ClaudeCodeReader::new),
            ..Claude::default()
        }),
        Box::new(Antigravity {
            paths,
            own,
            runner: None,
            schedule: AgySchedule::default(),
            plan: None,
        }),
    ]
}

/// Which agents run right now, excluding AgentCD's own agy children and their descendants.
pub fn running(own: &OwnPids) -> Vec<(SourceId, bool)> {
    let running = process::running_agents(&own.snapshot());
    vec![
        (SourceId::Codex, running.codex),
        (SourceId::Claude, running.claude),
        (SourceId::Antigravity, running.antigravity),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentcd_core::Origin;

    #[test]
    fn desktop_history_replaces_an_obsolete_cli_snapshot_and_tracks_updates() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("Cache/Cache_Data");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("index"), "SQLCacheWal3").unwrap();
        std::fs::write(cache.join("sqldb0"), []).unwrap();
        let code = tmp.path().join(".claude.json");
        let history = tmp.path().join("plan-usage-history.json");
        let now_ms = chrono::Utc::now().timestamp_millis();
        let old = now_ms - 83 * 86_400_000_i64;
        let cli = serde_json::json!({"cachedUsageUtilization":{
            "fetchedAtMs":old, "utilization":{"seven_day":{
                "utilization":90, "resets_at":"2026-11-27T13:55:00Z"
            }}
        }});
        std::fs::write(&code, cli.to_string()).unwrap();
        let mut reader = Claude {
            desktop: Some(ClaudeDesktopReader::new(cache)),
            code: Some(ClaudeCodeReader::new(code)),
            ..Claude::default()
        };
        let context = PollContext {
            now_ms,
            forced: false,
            panel_opened: false,
            running: true,
        };
        for used in [1, 12] {
            let sample = serde_json::json!({"version":2,"samples":[
                {"t":now_ms - 100, "org":"example", "u":{"sd":used}}
            ]});
            std::fs::write(&history, sample.to_string()).unwrap();
            let result = reader.poll(context);
            let Outcome::Found {
                origin,
                observed_ms,
                windows,
                ..
            } = result
            else {
                panic!("{result:?}");
            };
            assert_eq!(origin, Origin::ClaudeDesktopCache);
            assert_eq!(observed_ms, now_ms - 100);
            assert_eq!(windows.len(), 1);
            assert_eq!(windows[0].remaining_percent(), f64::from(100 - used));
            assert_eq!(windows[0].resets_at_ms, None);
        }
        std::fs::write(&history, b"{").unwrap();
        assert!(
            matches!(reader.poll(context), Outcome::Found { observed_ms, retained_error:Some(_), .. } if observed_ms == now_ms-100)
        );
        let later = PollContext {
            now_ms: now_ms + 7 * 86_400_000,
            ..context
        };
        assert!(reader.last_desktop.is_none());
        assert!(matches!(reader.poll(later), Outcome::Failed(_)));
        std::fs::write(&history, r#"{"version":2,"samples":[]}"#).unwrap();
        assert!(matches!(reader.poll(context), Outcome::NoData));
    }

    #[test]
    fn an_old_cli_reset_gives_desktop_history_its_weekly_reset() {
        const H: i64 = 3_600_000;
        const WEEK: i64 = 7 * 24 * H;
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("Cache/Cache_Data");
        let code = tmp.path().join(".claude.json");
        let now_ms = chrono::Utc::now().timestamp_millis();
        let reset = now_ms - 10 * WEEK - 5 * H;
        let write_cli = |org: &str| {
            let iso = chrono::DateTime::from_timestamp_millis(reset)
                .unwrap()
                .to_rfc3339();
            let cli = serde_json::json!({
                "oauthAccount": {"organizationUuid": org},
                "cachedUsageUtilization": {"fetchedAtMs": reset - 2 * 24 * H,
                    "utilization": {"seven_day": {"utilization": 50, "resets_at": iso}}}
            });
            std::fs::write(&code, cli.to_string()).unwrap();
        };
        write_cli("org-x");
        let sample = serde_json::json!({"version":2,"samples":[
            {"t":reset + 9 * WEEK - H, "org":"org-x", "u":{"sd":90}},
            {"t":reset + 9 * WEEK + 2 * H, "org":"org-x", "u":{"sd":0}},
            {"t":now_ms - 100, "org":"org-x", "u":{"sd":3}}
        ]});
        std::fs::write(
            tmp.path().join("plan-usage-history.json"),
            sample.to_string(),
        )
        .unwrap();
        let mut reader = Claude {
            desktop: Some(ClaudeDesktopReader::new(cache)),
            code: Some(ClaudeCodeReader::new(&code)),
            ..Claude::default()
        };
        let context = PollContext {
            now_ms,
            forced: false,
            panel_opened: false,
            running: true,
        };
        let weekly = |result: Outcome| match result {
            Outcome::Found { windows, .. } => (windows[0].resets_at_ms, windows[0].reset_estimated),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            weekly(reader.poll(context)),
            (Some(reset + 11 * WEEK), true)
        );
        // Desktop's files are unchanged: the new anchor alone must trigger a re-read.
        write_cli("other-org");
        assert_eq!(weekly(reader.poll(context)), (None, false));
        write_cli("org-x");
        assert_eq!(
            weekly(reader.poll(context)),
            (Some(reset + 11 * WEEK), true)
        );
    }

    #[test]
    fn windows_age_out_individually_even_without_a_reset_time() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("Cache/Cache_Data");
        let now_ms = chrono::Utc::now().timestamp_millis();
        let sample = serde_json::json!({"version":2,"samples":[
            {"t":now_ms, "u":{"sd":70,"fh":25}}
        ]});
        std::fs::write(
            tmp.path().join("plan-usage-history.json"),
            sample.to_string(),
        )
        .unwrap();
        let mut reader = Claude {
            desktop: Some(ClaudeDesktopReader::new(cache)),
            ..Claude::default()
        };
        let mut context = PollContext {
            now_ms,
            forced: true,
            panel_opened: false,
            running: false,
        };
        assert!(matches!(reader.poll(context), Outcome::Found { windows, .. } if windows.len()==2));
        context.forced = false;
        context.now_ms += 5 * 3_600_000;
        assert!(
            matches!(reader.poll(context), Outcome::Found { windows, .. } if windows.len()==1 && windows[0].used_percent == 70.0)
        );
        context.now_ms = now_ms + 7 * 86_400_000;
        assert!(matches!(reader.poll(context), Outcome::NoData));
    }

    fn snap(observed_ms: i64, origin: Origin) -> Snapshot {
        Snapshot {
            source: SourceId::Claude,
            origin,
            observed_ms,
            plan: None,
            windows: vec![],
        }
    }

    #[test]
    fn a_failed_desktop_read_keeps_its_last_good_values() {
        let mut last = None;
        let fresh = snap(200, Origin::ClaudeDesktopCache);
        assert!(keep_good(Ok(fresh.clone()), &mut last).is_ok());
        let kept = keep_good(Err(ReadError::Timeout), &mut last).unwrap();
        assert_eq!(kept.observed_ms, 200);
        // So an older Claude Code cache does not replace it.
        let old_code = Some(Ok(snap(100, Origin::ClaudeCodeCache)));
        assert_eq!(
            newer(Some(Ok(kept)), old_code).unwrap().origin,
            Origin::ClaudeDesktopCache
        );
        assert!(keep_good(Err(ReadError::NoData), &mut last).is_err());
        assert!(last.is_none());
        assert!(matches!(
            keep_good(Err(ReadError::Timeout), &mut last),
            Err(ReadError::Timeout)
        ));
    }

    #[test]
    fn same_second_prefers_reset_times_over_a_partial_sample() {
        let mut cli = snap(1000, Origin::ClaudeCodeCache);
        let mut desktop = snap(1250, Origin::ClaudeDesktopCache);
        let mut window = agentcd_core::QuotaWindow {
            kind: agentcd_core::WindowKind::SevenDay,
            name: None,
            minutes: Some(10080),
            used_percent: 5.0,
            resets_at_ms: None,
            reset_estimated: false,
        };
        desktop.windows.push(window.clone());
        window.resets_at_ms = Some(86400000);
        cli.windows.push(window);
        assert_eq!(
            newer(Some(Ok(desktop.clone())), Some(Ok(cli.clone()))),
            Ok(cli.clone())
        );
        desktop.observed_ms = 2000;
        assert_eq!(newer(Some(Ok(desktop.clone())), Some(Ok(cli))), Ok(desktop));
    }

    #[test]
    fn newest_claude_source_wins() {
        let desktop = Some(Ok(snap(200, Origin::ClaudeDesktopCache)));
        let code = Some(Ok(snap(100, Origin::ClaudeCodeCache)));
        assert_eq!(
            newer(desktop, code).unwrap().origin,
            Origin::ClaudeDesktopCache
        );
        let desktop = Some(Ok(snap(100, Origin::ClaudeDesktopCache)));
        let code = Some(Ok(snap(300, Origin::ClaudeCodeCache)));
        assert_eq!(
            newer(desktop, code).unwrap().origin,
            Origin::ClaudeCodeCache
        );
    }

    #[test]
    fn a_value_beats_an_error_and_failures_are_kept() {
        let ok = Some(Ok(snap(1, Origin::ClaudeCodeCache)));
        assert!(newer(Some(Err(ReadError::NotInstalled)), ok).is_ok());
        let result = newer(
            Some(Err(ReadError::Unsupported)),
            Some(Err(ReadError::NotInstalled)),
        );
        assert!(matches!(result, Err(ReadError::Unsupported)));
        let result = newer(
            Some(Err(ReadError::NotInstalled)),
            Some(Err(ReadError::NoData)),
        );
        assert!(matches!(result, Err(ReadError::NoData)));
        assert!(matches!(newer(None, None), Err(ReadError::NotInstalled)));
    }

    #[test]
    fn plan_names_are_prettified() {
        let mut snapshot = snap(1, Origin::CodexRollout);
        snapshot.source = SourceId::Codex;
        snapshot.plan = Some("prolite".into());
        match outcome(SourceId::Codex, Ok(snapshot), None) {
            Outcome::Found { plan, .. } => assert_eq!(plan.as_deref(), Some("Pro 5x")),
            other => panic!("{other:?}"),
        }
    }
}
