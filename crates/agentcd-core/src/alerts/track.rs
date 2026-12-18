use super::{Kind, Rule};
use crate::{
    analytics::{confirmed_reset, period_change, PeriodChange, MAX_GAP_MS, STALE_MS},
    QuotaWindow,
};

const MINUTE: i64 = 60_000;
const CONFIRM_WITHIN: i64 = 5 * MINUTE;

// Converting fractions via (1 - fraction) * 100 and back can miss a whole
// percent by one representable step at the scale of 100.
pub(super) fn threshold_value(window: &QuotaWindow) -> f64 {
    let value = window.remaining_percent();
    let whole = value.round();
    if (value - whole).abs() <= 100_f64.next_up() - 100.0 {
        whole
    } else {
        value
    }
}

pub(super) struct Track {
    pub window: QuotaWindow,
    pub observed: i64,
    pub rule: Rule,
    pub live: bool,
    pub reset: Option<i64>,
    anchor: Option<i64>,
    peak: f64,
    low: u128,
    before: u128,
    quiet_through: i64,
    interrupted: bool,
}

fn crossed(levels: &[u8], seen: &mut u128, previous: f64, current: f64) -> Option<u8> {
    let mut result = None;
    for &level in levels {
        let bit = 1u128 << level;
        if current <= f64::from(level) && *seen & bit == 0 {
            *seen |= bit;
            if previous > f64::from(level) {
                result = Some(level);
            }
        }
    }
    result
}

impl Track {
    pub fn new(window: &QuotaWindow, observed: i64, rule: Rule, now: i64) -> Self {
        let reset = confirmed_reset(window, observed);
        let mut track = Self {
            window: window.clone(),
            observed,
            rule,
            reset,
            live: true,
            anchor: reset,
            peak: window.used_percent,
            low: 0,
            before: 0,
            quiet_through: 0,
            interrupted: false,
        };
        track.baseline(now);
        track
    }

    fn baseline(&mut self, now: i64) {
        crossed(
            &self.rule.low,
            &mut self.low,
            0.,
            threshold_value(&self.window),
        );
        self.before(now, now);
    }

    pub fn valid(&self, now: i64) -> bool {
        self.live
            && (0..=STALE_MS).contains(&now.saturating_sub(self.observed))
            && !self.window.has_reset(now)
    }

    pub fn awaiting_confirmation(&self, now: i64) -> bool {
        self.live
            && self
                .reset
                .is_some_and(|at| (0..=CONFIRM_WITHIN).contains(&now.saturating_sub(at)))
    }

    pub fn reconfigure(&mut self, rule: Rule, now: i64) {
        self.rule = rule;
        self.quiet_through = now;
        self.baseline(now);
    }

    pub fn suspend(&mut self, now: i64) {
        self.interrupted = true;
        self.quiet_through = now;
        self.baseline(now);
    }

    pub fn reschedule(&mut self, minutes: u8) {
        self.before &= !(1u128 << minutes);
    }

    pub fn before(&mut self, last: i64, now: i64) -> Option<Kind> {
        let at = self.reset?;
        if !self.valid(now) {
            return None;
        }
        let minutes = |time| (at - time) as f64 / MINUTE as f64;
        crossed(
            &self.rule.before,
            &mut self.before,
            minutes(last),
            minutes(now),
        )
        .map(Kind::Before)
    }

    pub fn changed_period(&self, next: &QuotaWindow, observed: i64) -> PeriodChange {
        match (self.anchor, self.reset, confirmed_reset(next, observed)) {
            (Some(anchor), Some(old), Some(at)) => {
                period_change(anchor, old, observed, at, next.minutes.unwrap_or_default())
            }
            (None, None, None) if self.window.resets_at_ms == next.resets_at_ms => {
                PeriodChange::Same
            }
            _ => PeriodChange::Unknown,
        }
    }

    pub fn update(
        &mut self,
        next: &QuotaWindow,
        observed: i64,
        now: i64,
        resumed: i64,
        change: PeriodChange,
    ) -> Option<Kind> {
        let continuous = self.live && !self.interrupted && observed - self.observed <= MAX_GAP_MS;
        let after = resumed.max(self.quiet_through);
        let mut event = None;
        if change == PeriodChange::New {
            if continuous
                && self.rule.reset
                && self.peak >= 50.0
                && self
                    .reset
                    .is_some_and(|at| at > after && now - at <= CONFIRM_WITHIN)
            {
                event = Some(Kind::Reset);
            }
            self.low = 0;
            self.before = 0;
        } else if continuous && change == PeriodChange::Same && observed > after {
            event = crossed(
                &self.rule.low,
                &mut self.low,
                threshold_value(&self.window),
                threshold_value(next),
            )
            .map(Kind::Low);
        }
        self.reset = confirmed_reset(next, observed);
        if change == PeriodChange::Same {
            self.peak = self.peak.max(next.used_percent);
        } else {
            self.anchor = self.reset;
            self.peak = next.used_percent;
        }
        self.observed = observed;
        self.window.clone_from(next);
        self.live = true;
        self.interrupted = false;
        self.baseline(now);
        event
    }
}
