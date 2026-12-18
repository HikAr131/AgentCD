//! Codex: the newest `rate_limits` that Codex wrote into its rollout files
//! (`sessions/**/rollout-*.jsonl` and `archived_sessions/**`).

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::{ReadError, ReadResult};
use crate::fsutil::{modified_ms, read_tail};
use crate::model::{clamp_percent, Origin, QuotaWindow, Snapshot, SourceId, WindowKind};
use crate::time::{parse_iso8601_ms, plausible_ms};

/// Only the last 512 KiB of each rollout is read.
pub const TAIL_BYTES: u64 = 512 * 1024;
/// At most this many rollouts (newest first) are examined per read.
pub const MAX_FILES: usize = 40;
const MAX_DEPTH: usize = 8;

/// One rollout file; the newest one doubles as the cheap change fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolloutFile {
    pub path: PathBuf,
    pub modified_ms: i64,
    pub len: u64,
}

/// Every rollout under `sessions` and `archived_sessions`, newest modification first.
pub fn list_rollouts(codex_home: &Path) -> Vec<RolloutFile> {
    let mut out = Vec::new();
    for sub in ["sessions", "archived_sessions"] {
        walk(&codex_home.join(sub), 0, &mut out);
    }
    out.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| b.path.cmp(&a.path))
    });
    out
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<RolloutFile>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            walk(&entry.path(), depth + 1, out);
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !(name.starts_with("rollout-") && name.ends_with(".jsonl")) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        out.push(RolloutFile {
            path: entry.path(),
            modified_ms: modified_ms(&meta),
            len: meta.len(),
        });
    }
}

/// The newest rollout (path, modification time, length): when it is unchanged, so is the result.
pub fn fingerprint(codex_home: &Path) -> Option<RolloutFile> {
    list_rollouts(codex_home).into_iter().next()
}

/// Reads the newest usable `rate_limits` under `codex_home`.
pub fn read(codex_home: &Path) -> ReadResult<Snapshot> {
    if !codex_home.is_dir() {
        return Err(ReadError::NotInstalled);
    }
    read_files(&list_rollouts(codex_home))
}

/// Scans `files` (newest first). Stops at the first hit unless a later file was modified after
/// that hit's time, since only such a file can hold a newer line.
pub fn read_files(files: &[RolloutFile]) -> ReadResult<Snapshot> {
    let mut best: Option<Snapshot> = None;
    let mut examined = 0usize;
    let mut failures = 0usize;
    let mut last_error = ReadError::NoData;
    for file in files.iter().take(MAX_FILES) {
        if best
            .as_ref()
            .is_some_and(|b| file.modified_ms <= b.observed_ms)
        {
            break;
        }
        examined += 1;
        match newest_in_file(&file.path) {
            Ok(Some(found)) => {
                if best
                    .as_ref()
                    .is_none_or(|b| found.observed_ms > b.observed_ms)
                {
                    best = Some(found);
                }
            }
            Ok(None) => {}
            Err(error) => {
                failures += 1;
                last_error = error;
            }
        }
    }
    match best {
        Some(snapshot) => Ok(snapshot),
        // Every examined file failed to read: report why rather than "no data".
        None if examined > 0 && failures == examined => Err(last_error),
        None => Err(ReadError::NoData),
    }
}

/// The last usable `token_count` line in the file's tail.
pub fn newest_in_file(path: &Path) -> ReadResult<Option<Snapshot>> {
    let (tail, truncated) =
        read_tail(path, TAIL_BYTES).map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
    let mut lines: Vec<&[u8]> = tail.split(|b| *b == b'\n').collect();
    if truncated && !lines.is_empty() {
        lines.remove(0);
    }
    for raw in lines.into_iter().rev() {
        if crate::fsutil::find(raw, b"rate_limits").is_none()
            || crate::fsutil::find(raw, b"token_count").is_none()
        {
            continue;
        }
        let Ok(line) = std::str::from_utf8(raw) else {
            continue;
        };
        if let Some(snapshot) = parse_line(line.trim_end_matches('\r')) {
            return Ok(Some(snapshot));
        }
    }
    Ok(None)
}

/// One rollout line → a snapshot, when it is an `event_msg` / `token_count` line whose
/// `rate_limits` (bucket `codex`, null or absent) has at least one usable window.
pub fn parse_line(line: &str) -> Option<Snapshot> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v.get("type")?.as_str()? != "event_msg" {
        return None;
    }
    let payload = v.get("payload")?;
    if payload.get("type")?.as_str()? != "token_count" {
        return None;
    }
    let limits = payload.get("rate_limits")?.as_object()?;
    match limits.get("limit_id") {
        None | Some(Value::Null) => {}
        Some(Value::String(id)) if id == "codex" => {}
        Some(_) => return None,
    }
    let observed_ms = parse_iso8601_ms(v.get("timestamp")?.as_str()?)?;
    let mut windows: Vec<QuotaWindow> = Vec::new();
    for key in ["primary", "secondary"] {
        let Some(window) = limits.get(key).and_then(|w| parse_window(w, observed_ms)) else {
            continue;
        };
        if !windows
            .iter()
            .any(|w| w.kind == window.kind && w.minutes == window.minutes)
        {
            windows.push(window);
        }
    }
    if windows.is_empty() {
        return None;
    }
    let plan = limits
        .get("plan_type")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty() && p.len() <= 64)
        .map(str::to_owned);
    Some(Snapshot::new(
        SourceId::Codex,
        Origin::CodexRollout,
        observed_ms,
        plan,
        windows,
    ))
}

fn parse_window(value: &Value, observed_ms: i64) -> Option<QuotaWindow> {
    let obj = value.as_object()?;
    let used = clamp_percent(obj.get("used_percent")?.as_f64()?)?;
    let minutes = obj.get("window_minutes")?.as_f64()?;
    if !minutes.is_finite() || minutes < 0.5 || minutes > f64::from(u32::MAX) {
        return None;
    }
    let minutes = minutes.round() as u32;
    let kind = WindowKind::for_minutes(minutes);
    // An unusable absolute time (absent, 0, out of range) falls back to the relative one.
    let resets_at_ms = obj
        .get("resets_at")
        .and_then(Value::as_f64)
        .and_then(epoch_secs_ms)
        .or_else(|| {
            obj.get("resets_in_seconds")
                .and_then(Value::as_f64)
                .filter(|s| s.is_finite() && *s >= 0.0 && *s < 1e10)
                .map(|s| observed_ms + (s * 1000.0).round() as i64)
        });
    Some(QuotaWindow {
        kind,
        name: None,
        minutes: Some(kind.canonical_minutes(minutes)),
        used_percent: used,
        resets_at_ms,
        reset_estimated: false,
    })
}

fn epoch_secs_ms(secs: f64) -> Option<i64> {
    if !secs.is_finite() || secs <= 0.0 || secs > 1e11 {
        return None;
    }
    let ms = (secs * 1000.0).round() as i64;
    plausible_ms(ms).then_some(ms)
}

/// Re-reads only when the newest rollout changed (or when forced).
#[derive(Debug)]
pub struct CodexReader {
    home: PathBuf,
    cached: Option<(RolloutFile, ReadResult<Snapshot>)>,
}

impl CodexReader {
    pub fn new(codex_home: impl Into<PathBuf>) -> CodexReader {
        CodexReader {
            home: codex_home.into(),
            cached: None,
        }
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn fingerprint(&self) -> Option<RolloutFile> {
        fingerprint(&self.home)
    }

    pub fn read(&mut self, force: bool) -> ReadResult<Snapshot> {
        if !self.home.is_dir() {
            self.cached = None;
            return Err(ReadError::NotInstalled);
        }
        let files = list_rollouts(&self.home);
        let Some(newest) = files.first().cloned() else {
            self.cached = None;
            return Err(ReadError::NoData);
        };
        if !force {
            if let Some((seen, result)) = &self.cached {
                if *seen == newest {
                    return result.clone();
                }
            }
        }
        let result = read_files(&files);
        self.cached = match &result {
            Ok(_) | Err(ReadError::NoData) => Some((newest, result.clone())),
            Err(_) => None,
        };
        result
    }
}
