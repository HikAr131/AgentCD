//! Runs one worker thread per source. Each worker polls its reader on its own cadence, keeps the
//! last good snapshot when a later read fails, and reports changes through one callback.
use agentcd_core::{Origin, QuotaWindow, SourceId};
use serde::Serialize;
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Ok,
    Loading,
    NotInstalled,
    NoData,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// AgentCD itself cannot handle what it found (for example a new cache format).
    App,
    /// The system or the other app is in the way (permissions, a command that timed out).
    Environment,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorInfo {
    pub kind: ErrorKind,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceState {
    pub id: SourceId,
    pub enabled: bool,
    pub status: Status,
    pub running: bool,
    pub refreshing: bool,
    pub plan: Option<String>,
    pub origin: Option<Origin>,
    pub observed_ms: Option<i64>,
    pub error: Option<ErrorInfo>,
    pub windows: Vec<QuotaWindow>,
}

impl SourceState {
    pub fn is_fresh(&self, now_ms: i64) -> bool {
        self.enabled
            && self.status == Status::Ok
            && self.error.is_none()
            && self.observed_ms.is_some_and(|at| {
                at > 0
                    && (0..=agentcd_core::analytics::STALE_MS).contains(&now_ms.saturating_sub(at))
            })
    }

    fn new(id: SourceId, enabled: bool) -> Self {
        Self {
            id,
            enabled,
            status: Status::Loading,
            running: false,
            refreshing: false,
            plan: None,
            origin: None,
            observed_ms: None,
            error: None,
            windows: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub sources: Vec<SourceState>,
    pub updated_ms: i64,
}

/// What a reader found. `Unchanged` means the cheap check saw nothing new.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Unchanged,
    Found {
        origin: Origin,
        observed_ms: i64,
        plan: Option<String>,
        windows: Vec<QuotaWindow>,
        retained_error: Option<ErrorInfo>,
    },
    NoData,
    NotInstalled,
    Failed(ErrorInfo),
}

#[derive(Debug, Clone, Copy)]
pub struct PollContext {
    /// The user asked for fresh values (refresh button, or the source was just enabled).
    pub forced: bool,
    /// The panel opened since the last poll.
    pub panel_opened: bool,
    /// The agent's own app or CLI is running.
    pub running: bool,
    pub now_ms: i64,
}

pub trait SourceReader: Send + 'static {
    fn source(&self) -> SourceId;
    /// How long the worker sleeps between polls when nothing else wakes it.
    fn tick(&self) -> Duration;
    /// Reads, or returns `Outcome::Unchanged` when there is nothing to do this round. Expensive
    /// readers decide here whether a run is due.
    fn poll(&mut self, context: PollContext) -> Outcome;
    /// Whether a poll in this context will take long enough to show the refreshing state.
    fn is_slow(&self, _context: PollContext) -> bool {
        false
    }
}

/// Process ids AgentCD started itself (agy usage reports); they never count as the agent running.
pub use agentcd_core::OwnPids;

enum Command {
    Refresh,
    PanelOpened,
    Enabled(bool),
    Running(bool),
    Stop,
}

type Listener = Arc<dyn Fn(&AppState) + Send + Sync>;

type Observation = Arc<dyn Fn(&SourceState, i64) + Send + Sync>;

struct Inner {
    observation: Mutex<Option<Observation>>,
    epochs: Mutex<[u64; 3]>,
    published: Mutex<i64>,
    states: Mutex<Vec<SourceState>>,
    listener: Mutex<Option<Listener>>,
}

type Workers = Arc<Mutex<Vec<(SourceId, Sender<Command>)>>>;

#[derive(Clone)]
pub struct Monitor {
    inner: Arc<Inner>,
    workers: Workers,
    own_pids: OwnPids,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Monitor {
    pub fn new(enabled: impl Fn(SourceId) -> bool) -> Self {
        let states = SourceId::ALL
            .iter()
            .map(|id| SourceState::new(*id, enabled(*id)))
            .collect();
        Self {
            inner: Arc::new(Inner {
                states: Mutex::new(states),
                listener: Mutex::new(None),
                observation: Mutex::new(None),
                epochs: Mutex::new([0; 3]),
                published: Mutex::new(0),
            }),
            workers: Arc::new(Mutex::new(Vec::new())),
            own_pids: OwnPids::new(),
        }
    }

    pub fn pid_registry(&self) -> OwnPids {
        self.own_pids.clone()
    }

    pub fn set_listener(&self, listener: impl Fn(&AppState) + Send + Sync + 'static) {
        *lock(&self.inner.listener) = Some(Arc::new(listener));
    }

    pub fn on_read(&self, callback: impl Fn(&SourceState, i64) + Send + Sync + 'static) {
        *lock(&self.inner.observation) = Some(Arc::new(callback));
    }

    pub fn snapshot(&self) -> AppState {
        Self::state_at(&self.inner, now_ms())
    }

    // Keep the publication order separate from observed_ms, including during a clock rollback.
    fn state_at(inner: &Inner, now: i64) -> AppState {
        let mut published = lock(&inner.published);
        *published = now.max(published.saturating_add(1));
        AppState {
            sources: lock(&inner.states).clone(),
            updated_ms: *published,
        }
    }

    fn publish(inner: &Inner) {
        let state = Self::state_at(inner, now_ms());
        let listener = lock(&inner.listener).clone();
        if let Some(listener) = listener {
            listener(&state);
        }
    }

    fn update(inner: &Inner, source: SourceId, change: impl FnOnce(&mut SourceState)) {
        let changed = {
            let mut states = lock(&inner.states);
            let Some(state) = states.iter_mut().find(|state| state.id == source) else {
                return;
            };
            let before = state.clone();
            change(state);
            *state != before
        };
        if changed {
            Self::publish(inner);
        }
    }

    pub fn spawn(&self, mut reader: Box<dyn SourceReader>) {
        let source = reader.source();
        let (sender, receiver) = mpsc::channel();
        lock(&self.workers).push((source, sender));
        let inner = self.inner.clone();
        let enabled = lock(&inner.states)
            .iter()
            .any(|state| state.id == source && state.enabled);
        thread::Builder::new()
            .name(format!("agentcd-{}", source.key()))
            .spawn(move || worker(&inner, reader.as_mut(), &receiver, enabled))
            .expect("spawn monitor worker");
    }

    fn send(&self, source: Option<SourceId>, command: impl Fn() -> Command) {
        for (id, sender) in lock(&self.workers).iter() {
            if source.is_none_or(|wanted| wanted == *id) {
                let _ = sender.send(command());
            }
        }
    }

    pub fn refresh(&self, source: Option<SourceId>) {
        self.send(source, || Command::Refresh);
    }

    pub fn panel_opened(&self) {
        self.send(None, || Command::PanelOpened);
    }

    pub fn set_enabled(&self, source: SourceId, enabled: bool) {
        lock(&self.inner.epochs)[source as usize] += 1;
        Self::update(&self.inner, source, |state| {
            state.enabled = enabled;
            state.refreshing = false;
            if enabled {
                state.status = Status::Loading;
                state.error = None;
                state.windows.clear();
                state.observed_ms = None;
            }
        });
        self.send(Some(source), || Command::Enabled(enabled));
    }

    pub fn set_running(&self, source: SourceId, running: bool) {
        let changed = lock(&self.inner.states)
            .iter()
            .any(|state| state.id == source && state.running != running);
        if changed {
            Self::update(&self.inner, source, |state| state.running = running);
            self.send(Some(source), || Command::Running(running));
        }
    }

    pub fn stop(&self) {
        self.send(None, || Command::Stop);
    }
}

fn apply(state: &mut SourceState, outcome: Outcome) {
    match outcome {
        Outcome::Unchanged => {}
        Outcome::Found {
            origin,
            observed_ms,
            plan,
            windows,
            retained_error,
        } => {
            state.status = Status::Ok;
            state.origin = Some(origin);
            state.observed_ms = Some(observed_ms);
            state.plan = plan;
            state.windows = windows;
            state.error = retained_error;
        }
        Outcome::NoData | Outcome::NotInstalled if state.status == Status::Ok => {
            // The source stopped offering values (cache cleared, app uninstalled): say so.
            state.status = if matches!(outcome, Outcome::NoData) {
                Status::NoData
            } else {
                Status::NotInstalled
            };
            state.windows.clear();
            state.origin = None;
            state.observed_ms = None;
            state.error = None;
        }
        Outcome::NoData => {
            state.status = Status::NoData;
            state.error = None;
        }
        Outcome::NotInstalled => {
            state.status = Status::NotInstalled;
            state.error = None;
        }
        Outcome::Failed(error) => {
            // Claude already retains good values in its reader until their windows age out.
            if state.id == SourceId::Claude {
                state.windows.clear();
                state.origin = None;
                state.observed_ms = None;
                state.plan = None;
            }
            if state.status != Status::Ok || state.id == SourceId::Claude {
                state.status = Status::Error;
            }
            state.error = Some(error);
        }
    }
}

fn finish_read(inner: &Inner, source: SourceId, epoch: u64, started_ms: i64, outcome: Outcome) {
    let sampled = outcome != Outcome::Unchanged;
    let (current, changed) = {
        let epochs = lock(&inner.epochs);
        if epochs[source as usize] != epoch {
            return;
        }
        let mut states = lock(&inner.states);
        let Some(state) = states.iter_mut().find(|s| s.id == source && s.enabled) else {
            return;
        };
        let before = state.clone();
        state.refreshing = false;
        apply(state, outcome);
        (state.clone(), before != *state)
    };
    if sampled {
        let callback = lock(&inner.observation).clone();
        if let Some(callback) = callback {
            callback(&current, started_ms);
        }
    }
    if changed {
        Monitor::publish(inner);
    }
}

fn worker(
    inner: &Inner,
    reader: &mut dyn SourceReader,
    commands: &Receiver<Command>,
    mut enabled: bool,
) {
    let source = reader.source();
    let mut forced = true;
    let mut panel_opened = false;
    let mut running = false;
    let mut next_poll = Instant::now();
    loop {
        if enabled && Instant::now() >= next_poll {
            let epoch = lock(&inner.epochs)[source as usize];
            let context = PollContext {
                forced,
                panel_opened,
                running,
                now_ms: now_ms(),
            };
            if reader.is_slow(context) {
                Monitor::update(inner, source, |state| state.refreshing = true);
            }
            let outcome = reader.poll(context);
            if let Outcome::Failed(error) = &outcome {
                crate::log_warn!("{} read failed: {}", source.key(), error.code);
            }
            finish_read(inner, source, epoch, context.now_ms, outcome);
            forced = false;
            panel_opened = false;
            next_poll = Instant::now() + reader.tick();
        }
        let wait = next_poll
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(50));
        match commands.recv_timeout(if enabled {
            wait
        } else {
            Duration::from_secs(3600)
        }) {
            Ok(Command::Refresh) => {
                forced = true;
                next_poll = Instant::now();
            }
            Ok(Command::PanelOpened) => {
                panel_opened = true;
                next_poll = Instant::now();
            }
            Ok(Command::Enabled(value)) => {
                enabled = value;
                if enabled {
                    forced = true;
                    next_poll = Instant::now();
                }
            }
            Ok(Command::Running(value)) => {
                if value != running {
                    running = value;
                    next_poll = Instant::now();
                }
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentcd_core::WindowKind;

    fn found(used: f64) -> Outcome {
        Outcome::Found {
            origin: Origin::CodexRollout,
            observed_ms: 1,
            plan: Some("Pro".into()),
            retained_error: None,
            windows: vec![QuotaWindow {
                kind: WindowKind::SevenDay,
                name: None,
                minutes: Some(10080),
                used_percent: used,
                resets_at_ms: Some(2),
                reset_estimated: false,
            }],
        }
    }

    #[test]
    fn state_order_survives_a_clock_rollback() {
        let monitor = Monitor::new(|_| true);
        let prior = Monitor::state_at(&monitor.inner, now_ms() + 3_600_000).updated_ms;
        monitor.set_enabled(SourceId::Codex, false);
        assert!(monitor.snapshot().updated_ms > prior);
    }

    #[test]
    fn failure_keeps_the_last_good_values() {
        let mut state = SourceState::new(SourceId::Codex, true);
        apply(&mut state, found(40.0));
        apply(
            &mut state,
            Outcome::Failed(ErrorInfo {
                kind: ErrorKind::Environment,
                code: "io".into(),
            }),
        );
        assert_eq!(state.status, Status::Ok);
        assert_eq!(state.windows.len(), 1);
        assert!(state.error.is_some());
        apply(&mut state, Outcome::Unchanged);
        assert!(
            state.error.is_some(),
            "unchanged keeps the error until a read succeeds"
        );
        apply(&mut state, found(41.0));
        assert!(state.error.is_none());
    }

    #[test]
    fn expired_claude_values_are_not_restored_after_a_read_failure() {
        let mut state = SourceState::new(SourceId::Claude, true);
        let mut previous = found(80.0);
        if let Outcome::Found { origin, .. } = &mut previous {
            *origin = Origin::ClaudeDesktopCache;
        }
        apply(&mut state, previous);
        apply(
            &mut state,
            Outcome::Failed(ErrorInfo {
                kind: ErrorKind::App,
                code: "format".into(),
            }),
        );
        assert_eq!(state.status, Status::Error);
        assert!(state.windows.is_empty());
        assert!(state.observed_ms.is_none());
    }

    #[test]
    fn failure_without_values_is_an_error() {
        let mut state = SourceState::new(SourceId::Claude, true);
        apply(
            &mut state,
            Outcome::Failed(ErrorInfo {
                kind: ErrorKind::App,
                code: "format".into(),
            }),
        );
        assert_eq!(state.status, Status::Error);
    }

    #[test]
    fn values_that_disappear_are_cleared() {
        let mut state = SourceState::new(SourceId::Claude, true);
        apply(&mut state, found(40.0));
        apply(&mut state, Outcome::NoData);
        assert_eq!(state.status, Status::NoData);
        assert!(state.windows.is_empty());
    }

    #[test]
    fn only_fresh_read_attempts_for_the_enabled_epoch_reach_observers() {
        let monitor = Monitor::new(|_| true);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let captured = seen.clone();
        monitor.on_read(move |state, started| lock(&captured).push((state.id, started)));
        let id = SourceId::Codex;
        finish_read(&monitor.inner, id, 0, 10, found(10.0));
        monitor.set_running(SourceId::Claude, true);
        finish_read(&monitor.inner, id, 0, 11, Outcome::Unchanged);
        monitor.set_enabled(id, false);
        monitor.set_enabled(id, true);
        finish_read(&monitor.inner, id, 0, 12, found(79.0));
        finish_read(&monitor.inner, id, 2, 13, found(11.0));
        assert_eq!(*lock(&seen), vec![(id, 10), (id, 13)]);
        assert_eq!(monitor.snapshot().sources[0].windows[0].used_percent, 11.0);
    }

    struct Counting(Arc<Mutex<u32>>);
    impl SourceReader for Counting {
        fn source(&self) -> SourceId {
            SourceId::Codex
        }
        fn tick(&self) -> Duration {
            Duration::from_secs(3600)
        }
        fn poll(&mut self, _context: PollContext) -> Outcome {
            *lock(&self.0) += 1;
            found(10.0)
        }
    }

    #[test]
    fn worker_polls_at_start_and_on_refresh_and_publishes() {
        let polls = Arc::new(Mutex::new(0));
        let published = Arc::new(Mutex::new(0));
        let monitor = Monitor::new(|_| true);
        let seen = published.clone();
        monitor.set_listener(move |_| *lock(&seen) += 1);
        monitor.spawn(Box::new(Counting(polls.clone())));
        let wait = |target: u32| {
            for _ in 0..100 {
                if *lock(&polls) >= target {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        };
        wait(1);
        monitor.refresh(Some(SourceId::Codex));
        wait(2);
        assert_eq!(*lock(&polls), 2);
        assert!(*lock(&published) >= 1);
        assert_eq!(monitor.snapshot().sources[0].status, Status::Ok);
        monitor.stop();
    }
}
