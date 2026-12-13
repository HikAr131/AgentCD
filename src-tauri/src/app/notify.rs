//! When to notify: a window that mattered has reset, or a window just crossed the low threshold.
//! Only changes seen while the app runs count, so launching never fires a burst of notices.
use agentcd_core::{QuotaWindow, SourceId, WindowKind};
use std::collections::{HashMap, HashSet};

/// A reset is only worth telling when at least this much of the window had been used.
const RESET_WORTH_PERCENT: f64 = 50.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Reset {
        source: SourceId,
        window: QuotaWindow,
    },
    Low {
        source: SourceId,
        window: QuotaWindow,
        remaining: u32,
    },
}

type Key = (SourceId, WindowKind, Option<String>);

fn key(source: SourceId, window: &QuotaWindow) -> Key {
    (source, window.kind, window.name.clone())
}

fn period(window: &QuotaWindow) -> Option<i64> {
    window.resets_at_ms.map(|ms| ms / 60_000)
}

/// Whole remaining percent, following the panel's rule for partly used quotas near 0% or 100%.
pub fn remaining_percent(window: &QuotaWindow) -> u32 {
    let remaining = (100.0 - window.used_percent).clamp(0.0, 100.0);
    if remaining > 0.0 && remaining < 1.0 {
        return 1;
    }
    if remaining > 99.0 && remaining < 100.0 {
        return 99;
    }
    remaining.round() as u32
}

#[derive(Default)]
pub struct Notifier {
    last: HashMap<Key, QuotaWindow>,
    reset_sent: HashSet<(Key, Option<i64>)>,
    low_sent: HashSet<(Key, Option<i64>)>,
}

impl Notifier {
    /// Feed a fresh snapshot's windows. Returns low-quota notices for windows that crossed the
    /// threshold since the previous observation of the same period.
    pub fn observe(
        &mut self,
        source: SourceId,
        windows: &[QuotaWindow],
        threshold: u32,
        now_ms: i64,
    ) -> Vec<Notice> {
        let mut notices = Vec::new();
        for window in windows {
            let id = key(source, window);
            let current_period = period(window);
            let active = window.resets_at_ms.is_none_or(|at| at > now_ms);
            let remaining = remaining_percent(window);
            if let Some(previous) = self.last.get(&id) {
                let same_period = period(previous) == current_period;
                // A new period arrived before the clock noticed the old one end: tell it now.
                let previous_period = period(previous);
                let previous_ended = previous.resets_at_ms.is_some_and(|at| at <= now_ms);
                if !same_period
                    && previous_ended
                    && previous.used_percent >= RESET_WORTH_PERCENT
                    && self.reset_sent.insert((id.clone(), previous_period))
                {
                    notices.push(Notice::Reset {
                        source,
                        window: previous.clone(),
                    });
                }
                let crossed = remaining_percent(previous) > threshold && remaining <= threshold;
                if active
                    && same_period
                    && crossed
                    && self.low_sent.insert((id.clone(), current_period))
                {
                    notices.push(Notice::Low {
                        source,
                        window: window.clone(),
                        remaining,
                    });
                }
            } else if !active {
                // First seen already past its reset (an old cache read at launch): it reset
                // before AgentCD was watching, so it is not news.
                self.reset_sent.insert((id.clone(), current_period));
            }
            self.last.insert(id, window.clone());
        }
        notices
    }

    /// Call periodically. Returns reset notices for known windows whose reset time has passed.
    pub fn tick(&mut self, now_ms: i64) -> Vec<Notice> {
        let mut notices = Vec::new();
        for (id, window) in &self.last {
            let Some(at) = window.resets_at_ms else {
                continue;
            };
            if now_ms >= at
                && window.used_percent >= RESET_WORTH_PERCENT
                && self.reset_sent.insert((id.clone(), period(window)))
            {
                notices.push(Notice::Reset {
                    source: id.0,
                    window: window.clone(),
                });
            }
        }
        notices
    }

    pub fn forget(&mut self, source: SourceId) {
        self.last.retain(|id, _| id.0 != source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weekly(used: f64, resets_at_ms: Option<i64>) -> QuotaWindow {
        QuotaWindow {
            kind: WindowKind::SevenDay,
            name: None,
            minutes: Some(10080),
            used_percent: used,
            resets_at_ms,
        }
    }

    #[test]
    fn only_exactly_full_or_empty_quota_uses_that_percentage() {
        for (used, expected) in [(0.0, 100), (0.2, 99), (99.8, 1), (100.0, 0)] {
            assert_eq!(remaining_percent(&weekly(used, None)), expected);
        }
    }

    const NOW: i64 = 1_800_000_000_000;
    const LATER: i64 = NOW + 3_600_000;

    #[test]
    fn first_sight_never_notifies() {
        let mut notifier = Notifier::default();
        assert!(notifier
            .observe(SourceId::Codex, &[weekly(95.0, Some(LATER))], 20, NOW)
            .is_empty());
    }

    #[test]
    fn crossing_the_threshold_notifies_once_per_period() {
        let mut notifier = Notifier::default();
        notifier.observe(SourceId::Codex, &[weekly(70.0, Some(LATER))], 20, NOW);
        let notices = notifier.observe(SourceId::Codex, &[weekly(85.0, Some(LATER))], 20, NOW);
        assert!(matches!(
            notices.as_slice(),
            [Notice::Low { remaining: 15, .. }]
        ));
        notifier.observe(SourceId::Codex, &[weekly(60.0, Some(LATER))], 20, NOW);
        assert!(notifier
            .observe(SourceId::Codex, &[weekly(90.0, Some(LATER))], 20, NOW)
            .is_empty());
    }

    #[test]
    fn new_period_does_not_count_as_crossing() {
        let mut notifier = Notifier::default();
        notifier.observe(SourceId::Claude, &[weekly(10.0, Some(LATER))], 20, NOW);
        let next = LATER + 7 * 86_400_000;
        assert!(notifier
            .observe(SourceId::Claude, &[weekly(90.0, Some(next))], 20, NOW)
            .is_empty());
    }

    #[test]
    fn reset_notifies_once_and_only_when_it_mattered() {
        let mut notifier = Notifier::default();
        notifier.observe(SourceId::Antigravity, &[weekly(80.0, Some(LATER))], 20, NOW);
        assert!(notifier.tick(NOW).is_empty());
        assert_eq!(notifier.tick(LATER).len(), 1);
        assert!(notifier.tick(LATER + 60_000).is_empty());

        let mut quiet = Notifier::default();
        quiet.observe(SourceId::Codex, &[weekly(10.0, Some(LATER))], 20, NOW);
        assert!(quiet.tick(LATER).is_empty());
    }

    #[test]
    fn a_window_that_reset_before_launch_is_not_news() {
        let mut notifier = Notifier::default();
        let long_ago = NOW - 86_400_000;
        notifier.observe(SourceId::Codex, &[weekly(70.0, Some(long_ago))], 20, NOW);
        assert!(notifier.tick(NOW + 30_000).is_empty());
    }

    #[test]
    fn a_new_period_seen_before_the_clock_still_tells_the_reset() {
        let mut notifier = Notifier::default();
        notifier.observe(SourceId::Claude, &[weekly(80.0, Some(LATER))], 20, NOW);
        let next = LATER + 7 * 86_400_000;
        let notices = notifier.observe(SourceId::Claude, &[weekly(2.0, Some(next))], 20, LATER + 1);
        assert!(matches!(notices.as_slice(), [Notice::Reset { .. }]));
        assert!(notifier.tick(LATER + 60_000).is_empty(), "not told twice");
    }

    #[test]
    fn a_sliver_left_is_one_percent_not_zero() {
        assert_eq!(remaining_percent(&weekly(99.6, None)), 1);
        assert_eq!(remaining_percent(&weekly(100.0, None)), 0);
        assert_eq!(remaining_percent(&weekly(38.6, None)), 61);
    }
}
