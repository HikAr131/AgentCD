//! Adapters from the `agentcd-core` readers to the monitor's `SourceReader`, with each source's
//! cadence (PLAN 4.2).
use crate::app::{
    agy_schedule::{AgySchedule, Trigger},
    monitor::{ErrorInfo, ErrorKind, Outcome, PollContext, SourceReader},
};
use agentcd_core::{
    antigravity, claude_code, plan, process, CacheFingerprint, ClaudeCodeReader,
    ClaudeDesktopReader, CodexReader, OwnPids, Paths, ReadError, ReadResult, ScanMode, Snapshot,
    SourceId,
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
    fn desktop_for_round(&mut self, forced: bool) -> Option<ReadResult<Snapshot>> {
        let result = self.read_desktop(forced)?;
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
        let reader = self.desktop.as_mut()?;
        let fingerprint = reader.fingerprint();
        let full_due = self
            .last_full
            .is_none_or(|at| at.elapsed() >= CLAUDE_FULL_SCAN);
        let changed = fingerprint != self.last_fingerprint;
        if !(forced || full_due || changed) {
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
        self.last_fingerprint = reader.fingerprint();
        self.last_desktop = Some(result.clone());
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
        (Some(Ok(x)), Some(Ok(y))) => Ok(if y.observed_ms > x.observed_ms { y } else { x }),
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

impl SourceReader for Claude {
    fn source(&self) -> SourceId {
        SourceId::Claude
    }
    fn tick(&self) -> Duration {
        CLAUDE_TICK
    }
    fn poll(&mut self, context: PollContext) -> Outcome {
        let desktop = self.desktop_for_round(context.forced);
        let code = self.code.as_mut().map(|reader| reader.read(context.forced));
        let hint = self.plan_hint();
        outcome(SourceId::Claude, newer(desktop, code), hint)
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
