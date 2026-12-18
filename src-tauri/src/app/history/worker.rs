use super::*;
use agentcd_core::analytics::{Forecast, MAX_GAP_MS};
use chrono::TimeZone;
use db::Store;
use std::{collections::HashMap, time::Instant};

#[derive(Default)]
struct Cache {
    forecasts: HashMap<SeriesKey, (Sample, Forecast)>,
    chart: Option<(SeriesKey, HistoryResult)>,
    clock: Option<(i64, i32)>,
}

impl Cache {
    fn check_clock(&mut self, now: i64) {
        let Some(local) = Local.timestamp_millis_opt(now).single() else {
            *self = Self::default();
            return;
        };
        let offset = local.offset().local_minus_utc();
        if self.clock.is_some_and(|(prior, zone)| {
            prior > now || prior / 60_000 != now / 60_000 || zone != offset
        }) {
            *self = Self::default();
        }
        self.clock = Some((now, offset));
    }
}

pub(super) struct Worker<F> {
    data: Option<PathBuf>,
    config: Config,
    notify: F,
    store: Option<Store>,
    failed: bool,
    incompatible: bool,
    recovery_attempt: Option<Instant>,
    version: u64,
    last_clock_ms: i64,
    continuity: [Continuity; 3],
    selectable: [Vec<SeriesKey>; 3],
    cache: Cache,
}

impl<F: Fn(u64)> Worker<F> {
    pub(super) fn new(data: Option<PathBuf>, config: Config, notify: F, now: i64) -> Self {
        let mut worker = Self {
            data,
            config,
            notify,
            store: None,
            failed: false,
            incompatible: false,
            recovery_attempt: None,
            version: 0,
            last_clock_ms: now,
            continuity: Default::default(),
            selectable: Default::default(),
            cache: Default::default(),
        };
        // A crash between writing settings and committing the new boundary,
        // or a locked database during a pause, must never permit backfill.
        if worker.sync_config(config, now).is_err() {
            worker.store = None;
            worker.failed = true;
        }
        worker
    }

    fn open(&mut self, create: bool, now: i64) -> Reply<()> {
        let dir = self.data.as_deref().ok_or(UNAVAILABLE)?;
        self.incompatible = false;
        self.store = Store::open(dir, create, now, self.config.days).map_err(|err| {
            self.incompatible = err == db::OpenError::Incompatible;
            UNAVAILABLE
        })?;
        self.failed = false;
        Ok(())
    }

    fn changed(&mut self) {
        self.cache = Default::default();
        self.version += 1;
        (self.notify)(self.version);
    }

    fn check_clock(&mut self, now: i64) {
        if now < self.last_clock_ms {
            self.continuity = Default::default();
            self.changed();
        }
        self.last_clock_ms = now;
        self.cache.check_clock(now);
    }

    fn fault(&mut self) {
        self.store = None;
        self.continuity = Default::default();
        if !self.failed {
            self.failed = true;
            self.recovery_attempt = None;
            self.changed();
        }
    }

    // Only a visible insights request can recover from a temporary storage fault.
    // Coalesce consecutive requests from the three sources after a failed probe.
    fn recover(&mut self, now: i64) {
        if !self.failed
            || self.incompatible
            || self.data.is_none()
            || self
                .recovery_attempt
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        self.recovery_attempt = Some(Instant::now());
        if self.sync_config(self.config, now).is_ok() {
            self.recovery_attempt = None;
            self.changed();
        } else {
            self.store = None;
            self.failed = true;
        }
    }

    fn prune(&mut self, now: i64) {
        if let Some(store) = &mut self.store {
            match store.prune(now, self.config.days) {
                Ok(true) => self.changed(),
                Err(_) => self.fault(),
                Ok(false) => {}
            }
        }
    }

    fn sync_config(&mut self, next: Config, now: i64) -> Reply<()> {
        let reopen = self.store.is_none();
        if reopen {
            self.open(next.enabled, now)?;
        }
        if let Some(store) = &mut self.store {
            let reset: Vec<_> = SourceId::ALL
                .into_iter()
                .filter(|&s| next.records(s) && (reopen || !self.config.records(s)))
                .collect();
            store
                .configure(&reset, now, next)
                .map_err(|_| UNAVAILABLE)?;
        }
        Ok(())
    }

    fn configure(&mut self, next: Config, now: i64) -> Reply<()> {
        if !matches!(next.days, 7 | 14 | 30) {
            return Err(INVALID.into());
        }
        if let Err(error) = self.sync_config(next, now) {
            self.fault();
            // Only an explicit recording opt-in or destructive retention change
            // depends on storage. Live source toggles remain independent.
            if next.enabled && !self.config.enabled || next.days < self.config.days {
                return Err(error);
            }
        }
        for source in SourceId::ALL {
            if self.config.records(source) != next.records(source) {
                self.continuity[source as usize] = Default::default();
            }
        }
        self.config = next;
        self.changed();
        Ok(())
    }

    fn clear(&mut self, target: ClearTarget, now: i64) -> Reply<Cleared> {
        let ids = target.sources();
        if self.failed {
            return Err(UNAVAILABLE.into());
        }
        let mut deleted = 0;
        if let Some(mut store) = self.store.take() {
            deleted = store.clear(ids, now).map_err(|_| UNAVAILABLE)?;
            drop(store);
            self.open(false, now)?;
            if !self
                .store
                .as_ref()
                .ok_or(UNAVAILABLE)?
                .empty(ids)
                .map_err(|_| UNAVAILABLE)?
            {
                return Err(UNAVAILABLE.into());
            }
        }
        for &source in ids {
            self.continuity[source as usize] = Default::default();
            self.selectable[source as usize].clear();
        }
        self.changed();
        Ok(Cleared {
            deleted,
            version: self.version,
        })
    }

    fn observe(&mut self, observation: Observation, gap: bool) {
        let source = observation.source;
        if !self.config.records(source) {
            return;
        }
        if let Some(store) = &mut self.store {
            let state = &mut self.continuity[source as usize];
            let active = !state.active.is_empty();
            if gap {
                state.active.clear();
            }
            match store.record(observation, state) {
                Ok(changed) if changed || active && state.active.is_empty() => self.changed(),
                Ok(_) => {}
                Err(_) => self.fault(),
            }
        }
    }

    fn insights(&mut self, source: SourceState, now: i64) -> Insights {
        self.recover(now);
        let id = source.id as usize;
        let unavailable = if !self.config.sources[id] || !source.enabled {
            Some(Reason::Disabled)
        } else if source.status != Status::Ok || source.error.is_some() {
            Some(Reason::Unavailable)
        } else {
            None
        };
        let mut series = Vec::new();
        let mut items = Vec::new();
        for (index, window) in source.windows.iter().take(64).enumerate() {
            let item = Insight::current(
                source.id,
                index,
                window,
                source.observed_ms,
                now,
                unavailable,
            );
            if let Some(key) = &item.key {
                if !series.contains(key) {
                    series.push(key.clone());
                }
            }
            items.push(item);
        }
        if let Some(store) = &self.store {
            match store.series(source.id) {
                Ok(stored) => {
                    for key in stored {
                        if !series.contains(&key) {
                            series.push(key);
                        }
                    }
                }
                Err(_) => self.fault(),
            }
        }
        self.selectable[id].clone_from(&series);
        for item in &mut items {
            if item.reason.is_some_and(|r| r != Reason::JustStarted)
                || item.used_percent == Some(100.0)
            {
                continue;
            }
            let Some(key) = &item.key else {
                continue;
            };
            if self.failed {
                item.forecast.reason = Some(Reason::Storage);
            } else if !self.config.enabled {
                item.forecast.reason = Some(Reason::HistoryOff);
            } else if let Some(store) = &self.store {
                if !self.continuity[id].active.contains(key) {
                    item.forecast.reason = Some(Reason::Interrupted);
                    continue;
                }
                let Some(sample) = Sample::from_window(
                    &source.windows[item.index],
                    source.observed_ms.unwrap_or_default(),
                    now,
                ) else {
                    continue;
                };
                if let Some((prior, value)) = self.cache.forecasts.get(key) {
                    if *prior == sample
                        && now - sample.observed_ms <= MAX_GAP_MS
                        && value.exhausted_ms.is_none_or(|t| t > now)
                    {
                        item.forecast = value.clone();
                        continue;
                    }
                }
                match store.timeline(key, now) {
                    Ok(timeline) => {
                        item.forecast = forecast(&timeline, &Local, sample, now);
                        if self.cache.forecasts.len() < 64 {
                            self.cache
                                .forecasts
                                .insert(key.clone(), (sample, item.forecast.clone()));
                        }
                    }
                    Err(_) => {
                        self.fault();
                        item.forecast.reason = Some(Reason::Storage);
                    }
                }
            }
        }
        Insights {
            version: self.version,
            available: !self.failed,
            incompatible: self.incompatible,
            series,
            items,
        }
    }

    fn query(&mut self, query: HistoryQuery, now: i64) -> Reply<HistoryResult> {
        let key = &query.key;
        if !key.valid()
            || !matches!(query.days, 7 | 14 | 30)
            || query.date.as_ref().is_some_and(|d| d.len() != 10)
        {
            return Err(INVALID.into());
        }
        if self.failed {
            return Err(UNAVAILABLE.into());
        }
        if !self.selectable[key.source as usize].contains(key) {
            return Err(INVALID.into());
        }
        let mut result = match &self.cache.chart {
            Some((prior, chart)) if prior == key && chart.days.len() == query.days as usize => {
                chart.clone()
            }
            _ => {
                let chart = self.chart(key, query.days, now)?;
                if chart.points.len() <= 4096 {
                    self.cache.chart = Some((key.clone(), chart.clone()));
                }
                chart
            }
        };
        if let Some(date) = query.date {
            result.selected = Some(
                result
                    .days
                    .iter()
                    .find(|d| d.date == date)
                    .ok_or(INVALID)?
                    .clone(),
            );
        }
        Ok(result)
    }

    fn chart(&self, key: &SeriesKey, range: u8, now: i64) -> Reply<HistoryResult> {
        let timeline = match &self.store {
            Some(store) => store.timeline(key, now).map_err(|_| UNAVAILABLE)?,
            None => Timeline::new(key.minutes, []),
        };
        let start = calendar_start(&Local, now, range).ok_or(UNAVAILABLE)?;
        let (days, unassigned) = days(&timeline, &Local, now, range).ok_or(UNAVAILABLE)?;
        Ok(HistoryResult {
            version: self.version,
            retained_days: self.config.days,
            points: trend(&timeline, start, &days),
            days,
            selected: None,
            unassigned,
            habits: Habits::new(&timeline, &Local, now),
        })
    }

    pub(super) fn run(mut self, rx: mpsc::Receiver<Task>) {
        loop {
            let task = rx.recv_timeout(Duration::from_secs(30));
            let now = now_ms();
            self.check_clock(now);
            self.prune(now);
            match task {
                Ok(Task::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Ok(Task::Observe(observation, gap)) => self.observe(observation, gap),
                Ok(Task::Interrupt(source)) => {
                    let state = &mut self.continuity[source as usize];
                    if !state.active.is_empty() {
                        state.active.clear();
                        self.changed();
                    }
                }
                Ok(Task::Configure(next, reply)) => {
                    let result = self.configure(next, now);
                    if result.as_ref().err().map(String::as_str) == Some(UNAVAILABLE) {
                        self.fault();
                    }
                    let _ = reply.send(result);
                }
                Ok(Task::Clear(target, reply)) => {
                    let result = self.clear(target, now);
                    if result.is_err() {
                        self.fault();
                    }
                    let _ = reply.send(result);
                }
                Ok(Task::Query(query, reply)) => {
                    let result = self.query(query, now);
                    if result.as_ref().err().map(String::as_str) == Some(UNAVAILABLE) {
                        self.fault();
                    }
                    let _ = reply.send(result);
                }
                Ok(Task::Insights(source, reply)) => {
                    let _ = reply.send(Ok(self.insights(source, now)));
                }
            }
        }
    }
}

#[test]
fn review_wall_clock_rollback_invalidates_activity_after_cache_eviction() {
    let mut worker = Worker::new(None, Config::from(&Settings::default()), |_| {}, now_ms());
    worker.continuity[0].origin = Some(Origin::CodexRollout);
    worker.changed();
    worker.check_clock(worker.last_clock_ms - 1);
    assert!(worker.continuity[0].origin.is_none());
    assert_eq!(worker.version, 2);
}
