//! Read on demand. No response IDs, paths or user-provided labels cross the webview boundary.
mod agy;
pub mod artwork;
pub mod export;
mod history;
mod logs;
pub mod menu;
mod pricing;
#[cfg(test)]
mod tests;

use super::settings::SourceToggles;
use agentcd_core::{paths, SourceId};
use chrono::{DateTime, Local, NaiveDate, Utc};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

static REQUEST: AtomicU64 = AtomicU64::new(0);
static SCANNING: Mutex<()> = Mutex::new(());

pub fn next_request() -> u64 {
    REQUEST.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

#[derive(Default, Clone, Copy)]
struct Tokens {
    input: u64,
    output: u64,
    cached: u64,
    write: u64,
    hour: u64,
}

struct Response {
    end: i64,
    start: Option<i64>,
    tokens: Tokens,
    model: String,
    tier: String,
}

// Claude files share a settings toggle and response ID namespace, but not a chart row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
enum Agent {
    Codex,
    ClaudeCode,
    ClaudeDesktop,
    Antigravity,
}

impl Agent {
    fn source(self) -> SourceId {
        match self {
            Self::Codex => SourceId::Codex,
            Self::ClaudeCode | Self::ClaudeDesktop => SourceId::Claude,
            Self::Antigravity => SourceId::Antigravity,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    date: String,
    source: Agent,
    missing_tokens: bool,
    model: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    models: Vec<history::Model>,
    input: u64,
    output: u64,
    requests: u64,
    cost: Option<f64>,
    partial_cost: bool,
    measured_ms: u64,
    measured_output: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    rows: Vec<Usage>,
    partial: bool,
    older: bool,
}

struct Scan {
    progress: Option<tauri::ipc::Channel<u32>>,
    files: u32,
    last_progress: std::time::Instant,
    since: Option<NaiveDate>,
    now: i64,
    request: u64,
    seen: HashSet<(SourceId, String)>,
    records: BTreeMap<(NaiveDate, Agent, Option<&'static str>), Usage>,
    saved: BTreeMap<(NaiveDate, Agent), Usage>,
    deferred: Vec<(Agent, String, Response)>,
    partial: bool,
    older: bool,
}

fn local_day(time: i64) -> Option<NaiveDate> {
    DateTime::from_timestamp_millis(time).map(|t| t.with_timezone(&Local).date_naive())
}

impl Scan {
    fn new(since: Option<NaiveDate>, request: u64) -> Self {
        Self {
            progress: None,
            files: 0,
            last_progress: std::time::Instant::now(),
            since,
            now: Utc::now().timestamp_millis(),
            request,
            seen: HashSet::new(),
            records: BTreeMap::new(),
            saved: BTreeMap::new(),
            deferred: Vec::new(),
            partial: false,
            older: false,
        }
    }

    fn cancelled(&self) -> bool {
        self.request != 0 && self.request != REQUEST.load(Ordering::Relaxed)
    }

    fn progress(&mut self) {
        self.files += 1;
        if let Some(channel) = &self.progress {
            if self.last_progress.elapsed().as_millis() >= 180 && !self.cancelled() {
                let _ = channel.send(self.files);
                self.last_progress = std::time::Instant::now();
            }
        }
    }

    fn recent(&mut self, path: &Path) -> bool {
        let date = path
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(agentcd_core::time::system_time_ms)
            .and_then(local_day);
        if date.is_some() && date < self.since {
            self.older = true;
            return false;
        }
        true
    }

    // Give the client with saved usage first claim on IDs copied across Claude transcripts.
    fn claude(&mut self, agent: Agent, id: String, item: Response) {
        let other = match agent {
            Agent::ClaudeDesktop => Agent::ClaudeCode,
            _ => Agent::ClaudeDesktop,
        };
        if let Some(date) = local_day(item.end) {
            let covered = |client| {
                self.saved
                    .get(&(date, client))
                    .is_some_and(|row| row.input + row.output > 0)
            };
            if !covered(agent) && covered(other) {
                self.deferred.push((agent, id, item));
                return;
            }
        }
        self.count(agent, id, item);
    }

    fn count(&mut self, source: Agent, key: String, response: Response) {
        let Response {
            end,
            start,
            tokens: t,
            model,
            tier,
        } = response;
        if end < 1_577_836_800_000
            || end > self.now
            || (t.input == 0 && t.output == 0)
            || t.input > 1_000_000_000
            || t.output > 1_000_000_000
            || key.is_empty()
            || key.len() > 512
        {
            return;
        }
        let Some(date) = local_day(end) else { return };
        if Some(date) < self.since {
            self.older = true;
            return;
        }
        if !self.seen.insert((source.source(), key)) {
            return;
        }
        if self
            .saved
            .get(&(date, source))
            .is_some_and(|r| r.input + r.output > 0)
        {
            return;
        }
        let day = date.to_string();
        let (model, cost) = pricing::quote(&model, &tier, &day, &t);
        let row = self
            .records
            .entry((date, source, model))
            .or_insert_with(|| Usage {
                date: day,
                source,
                missing_tokens: false,
                model,
                models: Vec::new(),
                input: 0,
                output: 0,
                requests: 0,
                cost: None,
                partial_cost: false,
                measured_ms: 0,
                measured_output: 0,
            });
        row.input += t.input;
        row.output += t.output;
        row.requests += 1;
        if let Some(amount) = cost {
            *row.cost.get_or_insert(0.0) += amount;
        } else {
            row.partial_cost = true;
        }
        if let Some(ms) = start
            .and_then(|s| end.checked_sub(s))
            .filter(|dt| (100..=3_600_000).contains(dt) && t.output > 0)
        {
            row.measured_ms += ms as u64;
            row.measured_output += t.output;
        }
    }

    fn finish(mut self) -> Report {
        for (agent, id, response) in std::mem::take(&mut self.deferred) {
            self.count(agent, id, response);
        }
        history::merge(&mut self);
        Report {
            rows: self.records.into_values().collect(),
            partial: self.partial,
            older: self.older,
        }
    }
}

pub fn collect(
    since: Option<String>,
    sources: SourceToggles,
    request: u64,
    progress: Option<tauri::ipc::Channel<u32>>,
) -> Result<Report, String> {
    let since = since
        .map(|s| s.parse::<NaiveDate>().map_err(|_| "badDate".to_string()))
        .transpose()?;
    let _guard = SCANNING.lock().map_err(|_| "scanFailed")?;
    let mut scan = Scan::new(since, request);
    scan.progress = progress;
    history::supplement(&mut scan, &sources);
    if sources.codex {
        if let Some(root) = paths::codex_home() {
            for dir in ["sessions", "archived_sessions"] {
                logs::walk(&root.join(dir), SourceId::Codex, 0, &mut scan);
            }
        }
    }
    if sources.claude {
        let root = std::env::var_os("CLAUDE_CONFIG_DIR")
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| paths::home_dir().map(|p| p.join(".claude")));
        if let Some(root) = root {
            logs::walk(&root.join("projects"), SourceId::Claude, 0, &mut scan);
        }
    }
    if sources.antigravity {
        if let Some(root) = paths::gemini_home() {
            for dir in ["antigravity-cli", "antigravity", "antigravity-ide"] {
                agy::walk(&root.join(dir).join("conversations"), &mut scan);
            }
        }
    }
    if scan.cancelled() {
        return Err("cancelled".into());
    }
    Ok(scan.finish())
}
