//! Per-series, in-memory quota alerts. Both time and observations are supplied by the host.
mod batch;
mod rules;
#[cfg(test)]
mod tests;
mod track;
use crate::{
    analytics::{confirmed_reset, PeriodChange, Sample, SeriesKey, MAX_GAP_MS},
    Origin, QuotaWindow, SourceId,
};
use batch::Queue;
pub use rules::{Fields, Override, Pause, Period, Rule, Rules, Scope};
use std::collections::HashMap;
use track::Track;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Low(u8),
    Before(u8),
    Reset,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub source: SourceId,
    pub window: QuotaWindow,
    pub kind: Kind,
}

struct LastRead {
    observed: i64,
    origin: Origin,
    plan: Option<String>,
}

#[derive(Default)]
pub struct Engine {
    tracks: HashMap<SeriesKey, Track>,
    sources: HashMap<SourceId, LastRead>,
    rules: Rules,
    pause: Pause,
    clock: Option<i64>,
    resumed: i64,
    queue: Queue,
}

fn resolved(rules: &Rules, key: &SeriesKey) -> Rule {
    rules.resolve(
        key.source,
        &key.model_key,
        Period {
            kind: key.kind,
            minutes: key.minutes,
        },
    )
}

impl Engine {
    pub fn configure(&mut self, rules: &Rules, pause: &Pause, now: i64) {
        self.advance(now);
        if *pause != self.pause {
            if pause.active(now) || self.pause.active(now) {
                self.queue = Queue::default();
                self.resumed = now;
            }
            self.pause.clone_from(pause);
        }
        if *rules != self.rules {
            for (key, track) in &mut self.tracks {
                let rule = resolved(rules, key);
                if rule != track.rule {
                    self.queue.cancel_if(key, |kind| match kind {
                        Kind::Low(_) => rule.low != track.rule.low,
                        Kind::Before(_) => rule.before != track.rule.before,
                        Kind::Reset => rule.reset != track.rule.reset,
                    });
                    track.reconfigure(rule, now);
                }
            }
            self.rules.clone_from(rules);
        }
    }

    pub fn interrupt(&mut self, source: SourceId) {
        for (key, track) in &mut self.tracks {
            if key.source == source {
                track.live = false;
                self.queue.cancel(key);
            }
        }
    }

    pub fn disable(&mut self, source: SourceId) {
        self.interrupt(source);
        self.tracks.retain(|key, _| key.source != source);
        self.sources.remove(&source);
    }

    /// Do not replay clock events or compare observations across a suspended timer.
    pub fn suspend(&mut self, now: i64) {
        self.clock = Some(now);
        self.resumed = now;
        self.queue = Queue::default();
        self.sources.retain(|_, old| old.observed <= now);
        self.tracks.retain(|_, track| {
            track.suspend(now);
            track.observed <= now
        });
    }

    fn advance(&mut self, now: i64) {
        let Some(last) = self.clock.replace(now) else {
            return;
        };
        if now < last {
            self.suspend(now);
            return;
        }
        if let Pause::Until { until_ms } = self.pause {
            if last < until_ms && now >= until_ms {
                self.resumed = until_ms;
            }
        }
        let muted = self.pause.active(now);
        for (key, track) in &mut self.tracks {
            if let Some(event) = track.before(last, now) {
                if !muted
                    && track.reset.is_some_and(|at| match event {
                        Kind::Before(min) => at - i64::from(min) * 60_000 > self.resumed,
                        _ => false,
                    })
                {
                    self.queue.push(now, key, event);
                }
            }
        }
    }

    pub fn observe(
        &mut self,
        source: SourceId,
        origin: Origin,
        plan: Option<&str>,
        observed: i64,
        windows: &[QuotaWindow],
        now: i64,
    ) {
        self.advance(now);
        if let Some(last) = self.sources.get(&source) {
            if last.origin != origin || last.plan.as_deref() != plan {
                self.disable(source);
            } else if observed < last.observed {
                self.interrupt(source);
                return;
            }
        }
        let mut found = HashMap::<_, Option<&QuotaWindow>>::new();
        for window in windows {
            if Sample::from_window(window, observed, now).is_none() {
                continue;
            }
            let Some(key) = SeriesKey::for_window(source, window) else {
                continue;
            };
            let entry = found.entry(key).or_insert(Some(window));
            if let Some(prev) = *entry {
                if prev != window {
                    *entry = match (
                        confirmed_reset(prev, observed),
                        confirmed_reset(window, observed),
                    ) {
                        (None, Some(_)) => Some(window),
                        (Some(_), None) => Some(prev),
                        _ => None,
                    };
                }
            }
        }
        for (key, track) in &mut self.tracks {
            if key.source == source && !matches!(found.get(key), Some(Some(_))) {
                // An unchanged expired cache cannot deliver alerts, but a reader may return
                // it again in the short interval before the new period is published.
                if observed != track.observed
                    || !track.awaiting_confirmation(now)
                    || found.contains_key(key)
                {
                    track.live = false;
                }
                self.queue.cancel(key);
            }
        }
        if !found.values().any(Option::is_some) {
            return;
        }
        self.sources.insert(
            source,
            LastRead {
                observed,
                origin,
                plan: plan.map(str::to_owned),
            },
        );
        for (key, window) in found {
            let Some(window) = window else {
                continue;
            };
            let Some(track) = self.tracks.get_mut(&key) else {
                let rule = resolved(&self.rules, &key);
                self.tracks
                    .insert(key, Track::new(window, observed, rule, now));
                continue;
            };
            if observed == track.observed {
                if track.reset.is_none() && confirmed_reset(window, observed).is_some() {
                    self.queue.cancel(&key);
                    *track = Track::new(window, observed, track.rule.clone(), now);
                } else if *window != track.window
                    && !(track.reset.is_some() && confirmed_reset(window, observed).is_none())
                {
                    track.live = false;
                    self.queue.cancel(&key);
                }
                continue;
            }
            let change = track.changed_period(window, observed);
            if change != PeriodChange::Same || observed - track.observed > MAX_GAP_MS {
                self.queue.cancel(&key);
            } else if track.window.resets_at_ms != window.resets_at_ms {
                let next_reset = confirmed_reset(window, observed);
                self.queue.cancel_if(&key, |kind| {
                    if let (Kind::Before(min), Some(at)) = (kind, next_reset) {
                        if at - i64::from(min) * 60_000 > now {
                            track.reschedule(min);
                            return true;
                        }
                    }
                    false
                });
            }
            if let Some(kind) = track.update(window, observed, now, self.resumed, change) {
                if !self.pause.active(now) {
                    self.queue.push(now, &key, kind);
                }
            }
        }
    }

    pub fn tick(&mut self, now: i64) -> Vec<Notice> {
        self.advance(now);
        if self.pause.active(now) {
            return vec![];
        }
        self.queue.take(now, &self.tracks)
    }
}
