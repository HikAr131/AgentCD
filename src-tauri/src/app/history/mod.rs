//! Serializes history operations on one bounded, process-local worker.
mod db;
mod publish;
#[cfg(test)]
mod tests;
mod worker;

use super::{
    monitor::{SourceState, Status},
    settings::Settings,
};
use agentcd_core::{
    analytics::{
        calendar_start, days, forecast, trend, Habits, HistoryDay, Insight, Reason, Sample,
        SeriesKey, Timeline, TrendPoint,
    },
    time::now_ms,
    Origin, Snapshot, SourceId, WindowKind,
};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
        Arc,
    },
    thread,
    time::Duration,
};
use tauri::{AppHandle, Emitter};

const INVALID: &str = "invalidHistory";
const UNAVAILABLE: &str = "historyUnavailable";
type Reply<T> = Result<T, String>;
type Answer<T> = mpsc::Sender<Reply<T>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryQuery {
    pub key: SeriesKey,
    pub days: u8,
    pub date: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClearTarget {
    Codex,
    Claude,
    Antigravity,
    All,
}

impl ClearTarget {
    fn sources(self) -> &'static [SourceId] {
        match self {
            Self::Codex => &[SourceId::Codex],
            Self::Claude => &[SourceId::Claude],
            Self::Antigravity => &[SourceId::Antigravity],
            Self::All => &SourceId::ALL,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryResult {
    version: u64,
    retained_days: u8,
    points: Vec<TrendPoint>,
    days: Vec<HistoryDay>,
    selected: Option<HistoryDay>,
    unassigned: f64,
    habits: Habits,
}

#[derive(Serialize)]
pub struct Insights {
    version: u64,
    available: bool,
    incompatible: bool,
    series: Vec<SeriesKey>,
    items: Vec<Insight>,
}

#[derive(Serialize)]
pub struct Cleared {
    version: u64,
    deleted: usize,
}

#[derive(Clone, Serialize)]
struct Changed {
    version: u64,
}

#[derive(Clone, Copy)]
struct Config {
    enabled: bool,
    days: u8,
    sources: [bool; 3],
}

impl From<&Settings> for Config {
    fn from(settings: &Settings) -> Self {
        Self {
            enabled: settings.history_enabled,
            days: settings.history_days,
            sources: SourceId::ALL.map(|s| settings.sources.enabled(s)),
        }
    }
}

impl Config {
    fn records(&self, source: SourceId) -> bool {
        self.enabled && self.sources[source as usize]
    }
}

#[derive(Default)]
struct Continuity {
    origin: Option<Origin>,
    plan: Option<String>,
    active: HashSet<SeriesKey>,
    // After a context switch, reset each series when it next appears.
    rebased: Option<HashSet<SeriesKey>>,
}

struct Observation {
    source: SourceId,
    origin: Origin,
    plan: Option<String>,
    observed_ms: i64,
    started_ms: i64,
    points: Vec<(SeriesKey, Sample)>,
}

impl Observation {
    fn project(snapshot: &Snapshot, started_ms: i64, now: i64) -> Self {
        let source = snapshot.source;
        let mut points: Vec<(SeriesKey, Sample)> = Vec::new();
        let mut conflicts = HashSet::new();
        for w in snapshot.windows.iter().take(64) {
            if let (Some(key), Some(sample)) = (
                SeriesKey::for_window(source, w),
                Sample::from_window(w, snapshot.observed_ms, now),
            ) {
                if let Some((_, old)) = points.iter_mut().find(|(k, _)| *k == key) {
                    let detailed = sample.confirmed_reset(key.minutes).is_some();
                    let existing = old.confirmed_reset(key.minutes).is_some();
                    if detailed && !existing {
                        conflicts.remove(&key);
                        *old = sample;
                    } else if detailed == existing && *old != sample {
                        conflicts.insert(key);
                    }
                } else {
                    points.push((key, sample));
                }
            }
        }
        points.retain(|(k, _)| !conflicts.contains(k));
        Self {
            source,
            origin: snapshot.origin,
            plan: snapshot.plan.as_ref().filter(|s| s.len() <= 64).cloned(),
            observed_ms: snapshot.observed_ms,
            started_ms,
            points,
        }
    }
}

enum Task {
    Observe(Observation, bool),
    Interrupt(SourceId),
    Configure(Config, Answer<()>),
    Insights(SourceState, Answer<Insights>),
    Query(HistoryQuery, Answer<HistoryResult>),
    Clear(ClearTarget, Answer<Cleared>),
    Shutdown,
}

struct Port {
    tx: SyncSender<Task>,
    dropped: [AtomicBool; 3],
    recording: [AtomicBool; 3],
    closed: AtomicBool,
    worker: std::sync::Mutex<Option<thread::JoinHandle<()>>>,
}

#[derive(Clone)]
pub struct History(Arc<Port>);

impl History {
    pub fn new(data: Option<PathBuf>, settings: &Settings, app: AppHandle) -> Self {
        Self::start(data, settings, move |version| {
            let _ = app.emit_to("settings", "agentcd://history-changed", Changed { version });
        })
    }

    fn start(
        data: Option<PathBuf>,
        settings: &Settings,
        notify: impl Fn(u64) + Send + 'static,
    ) -> Self {
        Self::start_at(data, settings, notify, now_ms())
    }

    fn start_at(
        data: Option<PathBuf>,
        settings: &Settings,
        notify: impl Fn(u64) + Send + 'static,
        started_ms: i64,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(64);
        let config = Config::from(settings);
        let worker = thread::Builder::new()
            .name("agentcd-history".into())
            .spawn(move || {
                worker::Worker::new(data, config, notify, started_ms).run(rx);
            })
            .ok();
        Self(Arc::new(Port {
            tx,
            dropped: std::array::from_fn(|_| AtomicBool::new(false)),
            recording: SourceId::ALL.map(|s| AtomicBool::new(config.records(s))),
            closed: AtomicBool::new(false),
            worker: std::sync::Mutex::new(worker),
        }))
    }

    pub fn observe(&self, snapshot: &Snapshot, started_ms: i64) {
        let id = snapshot.source as usize;
        if self.0.closed.load(Ordering::Acquire) || !self.0.recording[id].load(Ordering::Acquire) {
            return;
        }
        let gap = self.0.dropped[id].swap(false, Ordering::AcqRel);
        let observation = Observation::project(snapshot, started_ms, now_ms());
        if self.0.tx.try_send(Task::Observe(observation, gap)).is_err() {
            self.0.dropped[id].store(true, Ordering::Release);
        }
    }

    pub fn interrupt(&self, source: SourceId) {
        let id = source as usize;
        if self.0.recording[id].load(Ordering::Acquire)
            && self.0.tx.try_send(Task::Interrupt(source)).is_err()
        {
            self.0.dropped[id].store(true, Ordering::Release);
        }
    }

    fn request<T>(&self, task: impl FnOnce(Answer<T>) -> Task) -> Reply<T> {
        if self.0.closed.load(Ordering::Acquire) {
            return Err(UNAVAILABLE.into());
        }
        let (reply, rx) = mpsc::channel();
        self.0.tx.send(task(reply)).map_err(|_| UNAVAILABLE)?;
        rx.recv().map_err(|_| UNAVAILABLE)?
    }

    pub fn configure(&self, settings: &Settings) -> Reply<()> {
        let config = Config::from(settings);
        self.request(|a| Task::Configure(config, a))?;
        for source in SourceId::ALL {
            self.0.recording[source as usize].store(config.records(source), Ordering::Release);
        }
        Ok(())
    }

    pub fn insights(&self, source: SourceState) -> Reply<Insights> {
        self.request(|a| Task::Insights(source, a))
    }

    pub fn query(&self, query: HistoryQuery) -> Reply<HistoryResult> {
        self.request(|a| Task::Query(query, a))
    }

    pub fn clear(&self, target: ClearTarget) -> Reply<Cleared> {
        self.request(|a| Task::Clear(target, a))
    }

    pub fn shutdown(&self) {
        let mut worker = super::state::lock(&self.0.worker);
        if !self.0.closed.swap(true, Ordering::AcqRel) {
            let _ = self.0.tx.send(Task::Shutdown);
            if let Some(thread) = worker.take() {
                let _ = thread.join();
            }
        }
    }
}
