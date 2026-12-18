//! When the Antigravity usage report is worth running. Each run starts `agy` for several seconds,
//! so it runs at launch, when asked, when the panel opens, while Antigravity is in use, and right
//! after a window resets — and backs off after a failure.
use std::time::{Duration, Instant};

const REPORT_GAP: Duration = Duration::from_secs(30);
const PANEL_GAP: Duration = Duration::from_secs(120);
const RUNNING_GAP: Duration = Duration::from_secs(300);
const IDLE_GAP: Duration = Duration::from_secs(3 * 3600);
const FAILURE_GAP: Duration = Duration::from_secs(900);

#[derive(Debug, Default, Clone)]
pub struct AgySchedule {
    last_run: Option<(i64, Instant)>,
    last_report: Option<Instant>,
    last_failed: bool,
    /// Reset times of the windows in the last successful report.
    resets: Vec<i64>,
}

#[derive(Debug, Clone, Copy)]
pub struct Trigger {
    pub forced: bool,
    pub panel_opened: bool,
    pub running: bool,
    pub now_ms: i64,
}

fn elapsed(since: i64, now: i64) -> Duration {
    Duration::from_millis(now.saturating_sub(since).max(0) as u64)
}

impl AgySchedule {
    pub fn due(&self, trigger: Trigger) -> bool {
        if trigger.forced {
            return true;
        }
        let Some((last, started)) = self.last_run else {
            return true;
        };
        let since = elapsed(last, trigger.now_ms).max(started.elapsed());
        if self.last_failed {
            return since >= FAILURE_GAP;
        }
        let reset_passed = self
            .resets
            .iter()
            .any(|at| *at > last && *at <= trigger.now_ms);
        reset_passed
            || (trigger.panel_opened && since >= PANEL_GAP)
            || (trigger.running && since >= RUNNING_GAP)
            || since >= IDLE_GAP
    }

    // The reader also supplies UTC for reset scheduling. Only real elapsed
    // time can release the CLI cooldown, even across a system clock edit.
    pub fn report_due(&self, _now_ms: i64) -> bool {
        self.report_due_at(Instant::now())
    }

    fn report_due_at(&self, now: Instant) -> bool {
        self.last_report
            .is_none_or(|last| now.saturating_duration_since(last) >= REPORT_GAP)
    }

    pub fn record_report(&mut self, _now_ms: i64) {
        self.last_report = Some(Instant::now());
    }

    pub fn record(&mut self, now_ms: i64, success: bool, resets: Vec<i64>) {
        self.last_run = Some((now_ms, Instant::now()));
        self.last_failed = !success;
        if success {
            self.resets = resets;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000_000;

    fn at(now_ms: i64) -> Trigger {
        Trigger {
            forced: false,
            panel_opened: false,
            running: false,
            now_ms,
        }
    }

    #[test]
    fn first_round_always_runs() {
        assert!(AgySchedule::default().due(at(T0)));
    }

    #[test]
    fn idle_runs_rarely_running_every_five_minutes() {
        let mut schedule = AgySchedule::default();
        schedule.record(T0, true, vec![]);
        assert!(!schedule.due(at(T0 + 10 * 60_000)));
        assert!(schedule.due(Trigger {
            running: true,
            ..at(T0 + 5 * 60_000)
        }));
        assert!(!schedule.due(Trigger {
            running: true,
            ..at(T0 + 4 * 60_000)
        }));
        assert!(schedule.due(at(T0 + 3 * 3_600_000)));
    }

    #[test]
    fn panel_gap_and_manual_server_refresh() {
        let mut schedule = AgySchedule::default();
        schedule.record(T0, true, vec![]);
        assert!(!schedule.due(Trigger {
            panel_opened: true,
            ..at(T0 + 60_000)
        }));
        assert!(schedule.due(Trigger {
            panel_opened: true,
            ..at(T0 + 121_000)
        }));
        assert!(schedule.due(Trigger {
            forced: true,
            ..at(T0 + 10_000)
        }));
    }

    #[test]
    fn only_the_cli_report_has_a_thirty_second_cooldown() {
        let mut schedule = AgySchedule::default();
        schedule.record(T0, true, vec![]);
        assert!(schedule.report_due(T0 + 1_000));

        schedule.record_report(T0 + 2_000);
        let finished = schedule.last_report.unwrap();
        assert!(!schedule.report_due_at(finished + Duration::from_millis(29_999)));
        assert!(schedule.report_due_at(finished + Duration::from_secs(30)));
    }

    #[test]
    fn manual_report_cooldown_survives_clock_rollback() {
        let mut schedule = AgySchedule::default();
        schedule.record_report(T0);
        let earlier = T0 - 3_600_000;
        assert!(schedule.due(Trigger {
            forced: true,
            ..at(earlier)
        }));
        assert!(!schedule.report_due(earlier));
        assert!(!schedule.report_due(T0 + 3_600_000));
        // Model thirty real seconds without waiting or changing the OS clock.
        schedule.last_report = Some(Instant::now() - REPORT_GAP);
        assert!(schedule.report_due(earlier + 30_000));
        schedule.record_report(earlier + 30_000);
        assert!(!schedule.report_due(earlier + 30_001));
    }

    #[test]
    fn a_reset_passing_triggers_one_run() {
        let mut schedule = AgySchedule::default();
        schedule.record(T0, true, vec![T0 + 60_000]);
        assert!(!schedule.due(at(T0 + 30_000)));
        assert!(schedule.due(at(T0 + 61_000)));
        schedule.record(T0 + 61_000, true, vec![T0 + 60_000]);
        assert!(!schedule.due(at(T0 + 120_000)));
    }

    #[test]
    fn failure_backs_off_unless_forced() {
        let mut schedule = AgySchedule::default();
        schedule.record(T0, false, vec![]);
        assert!(!schedule.due(Trigger {
            running: true,
            panel_opened: true,
            ..at(T0 + 10 * 60_000)
        }));
        assert!(schedule.due(at(T0 + 15 * 60_000)));
        assert!(schedule.due(Trigger {
            forced: true,
            ..at(T0 + 60_000)
        }));
    }
}
