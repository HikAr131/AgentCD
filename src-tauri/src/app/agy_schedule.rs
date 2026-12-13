//! When the Antigravity usage report is worth running. Each run starts `agy` for several seconds,
//! so it runs at launch, when asked, when the panel opens, while Antigravity is in use, and right
//! after a window resets — and backs off after a failure.
use std::time::Duration;

const REPORT_GAP: Duration = Duration::from_secs(30);
const PANEL_GAP: Duration = Duration::from_secs(120);
const RUNNING_GAP: Duration = Duration::from_secs(300);
const IDLE_GAP: Duration = Duration::from_secs(3 * 3600);
const FAILURE_GAP: Duration = Duration::from_secs(900);

#[derive(Debug, Default, Clone)]
pub struct AgySchedule {
    last_run_ms: Option<i64>,
    last_report_ms: Option<i64>,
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
        let Some(last) = self.last_run_ms else {
            return true;
        };
        let since = elapsed(last, trigger.now_ms);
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

    pub fn report_due(&self, now_ms: i64) -> bool {
        self.last_report_ms
            .is_none_or(|last| elapsed(last, now_ms) >= REPORT_GAP)
    }

    pub fn record_report(&mut self, now_ms: i64) {
        self.last_report_ms = Some(now_ms);
    }

    pub fn record(&mut self, now_ms: i64, success: bool, resets: Vec<i64>) {
        self.last_run_ms = Some(now_ms);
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
        assert!(!schedule.report_due(T0 + 31_999));
        assert!(schedule.report_due(T0 + 32_000));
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
