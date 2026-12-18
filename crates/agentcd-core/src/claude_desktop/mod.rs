//! Claude Desktop: cached usage responses and local plan usage samples.
//! Cookies, credentials and locked Chromium SQL databases are never opened.

mod blockfile;
pub mod body;
pub mod cadence;
mod history;
mod simple_cache;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{ReadError, ReadResult};
use crate::fsutil::modified_ms;
use crate::model::{Origin, QuotaWindow, Snapshot, SourceId};
use cadence::{OrgTag, WeeklyAnchor, WeeklySeries};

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
    /// The organization in the entry's URL.
    pub org: Option<OrgTag>,
}

impl Candidate {
    pub(crate) fn from_streams(
        stream0: &[u8],
        stream1: &[u8],
        file_ms: i64,
        org: Option<OrgTag>,
    ) -> ReadResult<Candidate> {
        let (head, json) = body::decode_response(stream0, stream1)?;
        let windows = body::usage_windows(&json)?;
        Ok(Candidate {
            observed_ms: head.date_ms.unwrap_or(file_ms),
            file_ms,
            windows,
            org,
        })
    }
}

/// What one scan of the HTTP cache gives.
pub(crate) struct HttpRead {
    pub snapshot: Snapshot,
    /// The organization of the entry the snapshot came from.
    pub org: Option<OrgTag>,
    /// The newest real weekly reset of any entry, which may be an older one than the snapshot's.
    pub anchor: Option<WeeklyAnchor>,
}

/// The newest candidate (by `Date`, then file time); the first error when none decoded.
pub(crate) fn choose(results: Vec<ReadResult<Candidate>>) -> ReadResult<HttpRead> {
    let mut best: Option<Candidate> = None;
    let mut anchor: Option<WeeklyAnchor> = None;
    let mut first_error = None;
    for result in results {
        match result {
            Ok(c) => {
                if let Some(a) = WeeklyAnchor::from_windows(&c.windows, c.observed_ms, c.org) {
                    if anchor.is_none_or(|seen| a.observed_ms > seen.observed_ms) {
                        anchor = Some(a);
                    }
                }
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
        (Some(c), _) => Ok(HttpRead {
            snapshot: Snapshot::new(
                SourceId::Claude,
                Origin::ClaudeDesktopCache,
                c.observed_ms,
                None,
                c.windows,
            ),
            org: c.org,
            anchor,
        }),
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
    /// The newest weekly reset the HTTP cache gave, kept after the cache stops giving one.
    http_anchor: Option<WeeklyAnchor>,
    /// A weekly reset read elsewhere, see [`ClaudeDesktopReader::set_weekly_anchor`].
    anchor_hint: Option<WeeklyAnchor>,
}

impl ClaudeDesktopReader {
    /// For the standard Cache/Cache_Data layout, also watch the app's plan history.
    pub fn new(cache_dir: impl Into<PathBuf>) -> ClaudeDesktopReader {
        ClaudeDesktopReader {
            dir: cache_dir.into(),
            backend: None,
            blockfile: blockfile::State::default(),
            simple: simple_cache::State::default(),
            http_anchor: None,
            anchor_hint: None,
        }
    }

    /// A weekly reset from another real reading of the account (Claude Code's cache). When a
    /// reading has no weekly reset, it is carried over or projected from the newest anchor the
    /// plan history agrees with ([`cadence`]). Takes effect at the next [`read`](Self::read).
    pub fn set_weekly_anchor(&mut self, anchor: Option<WeeklyAnchor>) {
        self.anchor_hint = anchor;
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
        if let Ok(HttpRead {
            anchor: Some(anchor),
            ..
        }) = &http
        {
            if self
                .http_anchor
                .is_none_or(|seen| anchor.observed_ms >= seen.observed_ms)
            {
                self.http_anchor = Some(*anchor);
            }
        }
        let Some(path) = self.history_path() else {
            return http.map(|read| read.snapshot);
        };
        let (history, series) = match history::read(&path) {
            Ok((sample, series)) => (Ok(sample), series),
            Err(e) => (Err(e), WeeklySeries::default()),
        };
        // The organization of the reading kept: the history's own, or the cache entry's.
        let mut org = series.org;
        let mut result = match (http, history) {
            (Ok(full), Ok(sample)) => {
                // HTTP Date has only second precision. The same response can be
                // recorded a few milliseconds later in the less detailed history.
                let (cached, sample_ms) = (&full.snapshot, sample.observed_ms);
                if sample_ms / 1000 > cached.observed_ms / 1000 || cached.windows.is_empty() {
                    Ok(sample)
                } else {
                    org = full.org;
                    Ok(full.snapshot)
                }
            }
            (Ok(full), _) => {
                org = full.org;
                Ok(full.snapshot)
            }
            (_, Ok(sample)) => Ok(sample),
            (Err(e), Err(other)) if other.is_failure() || e == ReadError::NotInstalled => {
                Err(other)
            }
            (Err(e), _) => Err(e),
        };
        if let Ok(snapshot) = &mut result {
            let anchors = [self.http_anchor, self.anchor_hint];
            cadence::fill_weekly_reset(snapshot, org, &anchors, &series);
        }
        result
    }

    fn read_http(&mut self, mode: ScanMode) -> ReadResult<HttpRead> {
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
