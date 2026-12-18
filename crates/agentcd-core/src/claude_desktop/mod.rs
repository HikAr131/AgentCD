//! Claude Desktop: cached usage responses and local plan usage samples.
//! Cookies, credentials and locked Chromium SQL databases are never opened.

mod blockfile;
pub mod body;
mod history;
mod simple_cache;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{ReadError, ReadResult};
use crate::fsutil::modified_ms;
use crate::model::{Origin, QuotaWindow, Snapshot, SourceId};

/// The cache layout found in a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Blockfile,
    SimpleCache,
}

/// Blockfile when `index` and `data_1` exist; simple cache when `index-dir` or an entry file does.
pub fn detect_backend(dir: &Path) -> Option<Backend> {
    if dir.join("index").is_file() && dir.join("data_1").is_file() {
        return Some(Backend::Blockfile);
    }
    if dir.join("index-dir").is_dir() {
        return Some(Backend::SimpleCache);
    }
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten().take(256) {
        if entry
            .file_name()
            .to_str()
            .is_some_and(simple_cache::is_entry_name)
        {
            return Some(Backend::SimpleCache);
        }
    }
    None
}

/// One decoded usage entry.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Candidate {
    pub observed_ms: i64,
    /// Modification time of the file holding the body: breaks `observed_ms` ties.
    pub file_ms: i64,
    pub windows: Vec<QuotaWindow>,
}

impl Candidate {
    pub(crate) fn from_streams(
        stream0: &[u8],
        stream1: &[u8],
        file_ms: i64,
    ) -> ReadResult<Candidate> {
        let (head, json) = body::decode_response(stream0, stream1)?;
        let windows = body::usage_windows(&json)?;
        Ok(Candidate {
            observed_ms: head.date_ms.unwrap_or(file_ms),
            file_ms,
            windows,
        })
    }
}

/// The newest candidate (by `Date`, then file time); the first error when none decoded.
pub(crate) fn choose(results: Vec<ReadResult<Candidate>>) -> ReadResult<Snapshot> {
    let mut best: Option<Candidate> = None;
    let mut first_error = None;
    for result in results {
        match result {
            Ok(c) => {
                let newer = best
                    .as_ref()
                    .is_none_or(|b| (c.observed_ms, c.file_ms) > (b.observed_ms, b.file_ms));
                if newer {
                    best = Some(c);
                }
            }
            Err(e) => {
                first_error.get_or_insert(e);
            }
        }
    }
    match (best, first_error) {
        (Some(c), _) => Ok(Snapshot::new(
            SourceId::Claude,
            Origin::ClaudeDesktopCache,
            c.observed_ms,
            None,
            c.windows,
        )),
        (None, Some(e)) => Err(e),
        (None, None) => Err(ReadError::NoData),
    }
}

/// How much work a read may do. A quick read never discovers new entries (Desktop switching to
/// another query or organization), so the caller should still run a full scan now and then
/// (PLAN 4.2: at least every 10 minutes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    /// Re-read the entries found last time (about 1 ms); falls back to a full scan when none is
    /// remembered or one of them vanished.
    Quick,
    /// Scan the whole cache (tens of milliseconds on a 16 MB `data_1`).
    Full,
}

/// Modification times and sizes of the files a change would touch. Compare two fingerprints to
/// decide whether a read is needed; the value itself is opaque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheFingerprint(Vec<(PathBuf, i64, u64)>);

fn stat_all(paths: impl IntoIterator<Item = PathBuf>) -> CacheFingerprint {
    CacheFingerprint(
        paths
            .into_iter()
            .map(|p| {
                let (m, l) = fs::metadata(&p)
                    .map(|m| (modified_ms(&m), m.len()))
                    .unwrap_or((0, 0));
                (p, m, l)
            })
            .collect(),
    )
}

/// Stateful reader: remembers where the usage entries were, so repeated reads are cheap.
#[derive(Debug)]
pub struct ClaudeDesktopReader {
    dir: PathBuf,
    backend: Option<Backend>,
    blockfile: blockfile::State,
    simple: simple_cache::State,
}

impl ClaudeDesktopReader {
    /// For the standard Cache/Cache_Data layout, also watch the app's plan history.
    pub fn new(cache_dir: impl Into<PathBuf>) -> ClaudeDesktopReader {
        ClaudeDesktopReader {
            dir: cache_dir.into(),
            backend: None,
            blockfile: blockfile::State::default(),
            simple: simple_cache::State::default(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn history_path(&self) -> Option<PathBuf> {
        if !self.dir.ends_with("Cache/Cache_Data") {
            return None;
        }
        Some(self.dir.parent()?.parent()?.join("plan-usage-history.json"))
    }

    /// The HTTP cache backend seen by the last read, if supported.
    pub fn backend(&self) -> Option<Backend> {
        self.backend
    }

    /// `None` when neither the HTTP cache nor the plan history exists.
    pub fn fingerprint(&self) -> Option<CacheFingerprint> {
        let history = self.history_path();
        if !self.dir.is_dir() && !history.as_ref().is_some_and(|p| p.is_file()) {
            return None;
        }
        let mut paths = vec![self.dir.clone()];
        paths.extend(history);
        match detect_backend(&self.dir) {
            Some(Backend::Blockfile) => paths.extend(blockfile::watched_files(&self.dir)),
            Some(Backend::SimpleCache) => paths.extend(self.simple.remembered_files(&self.dir)),
            None => {}
        }
        Some(stat_all(paths))
    }

    pub fn read(&mut self, mode: ScanMode) -> ReadResult<Snapshot> {
        let http = self.read_http(mode);
        let Some(path) = self.history_path() else {
            return http;
        };
        match (http, history::read(&path)) {
            (Ok(full), Ok(sample)) => {
                // HTTP Date has only second precision. The same response can be
                // recorded a few milliseconds later in the less detailed history.
                if sample.observed_ms / 1000 > full.observed_ms / 1000 || full.windows.is_empty() {
                    Ok(sample)
                } else {
                    Ok(full)
                }
            }
            (Ok(full), _) => Ok(full),
            (_, Ok(sample)) => Ok(sample),
            (Err(e), Err(other)) if other.is_failure() || e == ReadError::NotInstalled => {
                Err(other)
            }
            (Err(e), _) => Err(e),
        }
    }

    fn read_http(&mut self, mode: ScanMode) -> ReadResult<Snapshot> {
        if !self.dir.is_dir() {
            self.reset();
            return Err(ReadError::NotInstalled);
        }
        let backend = detect_backend(&self.dir);
        if backend != self.backend {
            self.reset();
            self.backend = backend;
        }
        let full = mode == ScanMode::Full;
        let results = match backend {
            None => return Err(ReadError::NoData),
            Some(Backend::Blockfile) => blockfile::read(&self.dir, &mut self.blockfile, full)?,
            Some(Backend::SimpleCache) => simple_cache::read(&self.dir, &mut self.simple, full)?,
        };
        choose(results)
    }

    fn reset(&mut self) {
        self.backend = None;
        self.blockfile.clear();
        self.simple.clear();
    }
}

/// One-shot full read of a cache folder.
pub fn read(cache_dir: &Path) -> ReadResult<Snapshot> {
    ClaudeDesktopReader::new(cache_dir).read(ScanMode::Full)
}
