//! Read on demand. No response IDs, paths or user-provided labels cross the webview boundary.
mod agy;
pub mod export;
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    date: String,
    source: SourceId,
    model: Option<&'static str>,
    input: u64,
    output: u64,
    requests: u64,
    cost: Option<f64>,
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
    records: BTreeMap<(NaiveDate, SourceId, Option<&'static str>), Usage>,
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

    fn count(&mut self, source: SourceId, key: String, response: Response) {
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
        if !self.seen.insert((source, key)) {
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
                model,
                input: 0,
                output: 0,
                requests: 0,
                cost: Some(0.0),
                measured_ms: 0,
                measured_output: 0,
            });
        row.input += t.input;
        row.output += t.output;
        row.requests += 1;
        row.cost = row.cost.zip(cost).map(|(sum, c)| sum + c);
        if let Some(ms) = start
            .and_then(|s| end.checked_sub(s))
            .filter(|dt| (100..=3_600_000).contains(dt) && t.output > 0)
        {
            row.measured_ms += ms as u64;
            row.measured_output += t.output;
        }
    }

    fn finish(self) -> Report {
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
