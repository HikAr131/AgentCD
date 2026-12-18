//! Chromium's simple cache (Claude Desktop on macOS and Linux): one `<16 hex>_0` file per entry.
//!
//! ```text
//! [header 24][key][stream 1: body][EOF1 24][stream 0: response info][key SHA-256 32, optional][EOF0 24]
//! header = u64 magic | u32 version (5) | u32 key length | u32 key hash | u32 padding
//! EOF    = u64 magic | u32 flags | u32 CRC-32 | u32 stream size | u32 padding
//! ```

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use super::cadence::OrgTag;
use super::Candidate;
use crate::error::{ReadError, ReadResult};
use crate::fsutil::{modified_ms, read_capped, u32_le, u64_le};
use crate::time::now_ms;

const HEADER_MAGIC: u64 = 0xfcfb_6d1b_a772_5c30;
const EOF_MAGIC: u64 = 0xf4fa_6f45_970d_41d8;
const VERSION: u32 = 5;
const HEADER: usize = 24;
const EOF: usize = 24;
const FLAG_KEY_SHA256: u32 = 0x2;
const SHA256: usize = 32;
/// Entry files larger than this are skipped.
pub const MAX_FILE: u64 = 1 << 20;
const MAX_KEY: usize = 8192;
const SEARCH_MAX_AGE_MS: i64 = 7 * 24 * 3600 * 1000;
const SEARCH_MAX_READS: usize = 4000;

#[derive(Debug, Clone)]
struct Remembered {
    name: String,
    modified_ms: i64,
    len: u64,
    candidate: Candidate,
}

#[derive(Debug, Default)]
pub(crate) struct State {
    remembered: Vec<Remembered>,
}

impl State {
    pub fn clear(&mut self) {
        self.remembered.clear();
    }

    pub fn remembered_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.remembered.iter().map(|r| dir.join(&r.name)).collect()
    }
}

pub(crate) fn is_entry_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 18
        && b[16..] == *b"_0"
        && b[..16]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

/// Header and key, or `None` when the file is not an entry file.
fn read_key(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; HEADER];
    file.read_exact(&mut header).ok()?;
    if u64_le(&header, 0) != Some(HEADER_MAGIC) || u32_le(&header, 8) != Some(VERSION) {
        return None;
    }
    let key_len = u32_le(&header, 12)? as usize;
    if key_len == 0 || key_len > MAX_KEY {
        return None;
    }
    let mut key = vec![0u8; key_len];
    file.read_exact(&mut key).ok()?;
    String::from_utf8(key).ok()
}

/// Splits an entry file into (key, stream 0, stream 1), validating every offset.
pub(crate) fn split_entry(bytes: &[u8]) -> Result<(&str, &[u8], &[u8]), &'static str> {
    if bytes.len() < HEADER + 2 * EOF {
        return Err("short entry file");
    }
    if u64_le(bytes, 0) != Some(HEADER_MAGIC) {
        return Err("bad header magic");
    }
    if u32_le(bytes, 8) != Some(VERSION) {
        return Err("unknown entry version");
    }
    let key_len = u32_le(bytes, 12).ok_or("short header")? as usize;
    if key_len == 0 || key_len > MAX_KEY || HEADER + key_len > bytes.len() {
        return Err("bad key length");
    }
    let key = std::str::from_utf8(&bytes[HEADER..HEADER + key_len]).map_err(|_| "key not text")?;
    let eof0 = bytes.len() - EOF;
    if u64_le(bytes, eof0) != Some(EOF_MAGIC) {
        return Err("bad EOF0 magic");
    }
    let flags0 = u32_le(bytes, eof0 + 8).ok_or("short EOF0")?;
    let size0 = u32_le(bytes, eof0 + 16).ok_or("short EOF0")? as usize;
    let s0_end = eof0
        .checked_sub(if flags0 & FLAG_KEY_SHA256 != 0 {
            SHA256
        } else {
            0
        })
        .ok_or("bad stream 0")?;
    let s0_start = s0_end.checked_sub(size0).ok_or("bad stream 0 size")?;
    let eof1 = s0_start.checked_sub(EOF).ok_or("bad stream 0 size")?;
    if eof1 < HEADER + key_len {
        return Err("bad stream 0 size");
    }
    if u64_le(bytes, eof1) != Some(EOF_MAGIC) {
        return Err("bad EOF1 magic");
    }
    let size1 = u32_le(bytes, eof1 + 16).ok_or("short EOF1")? as usize;
    let s1_start = HEADER + key_len;
    if s1_start + size1 != eof1 {
        return Err("bad stream 1 size");
    }
    Ok((key, &bytes[s0_start..s0_end], &bytes[s1_start..eof1]))
}

fn read_entry(path: &Path) -> ReadResult<Candidate> {
    let meta = fs::metadata(path).map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
    let bytes = read_capped(path, MAX_FILE)
        .map_err(|e| ReadError::from_io(&e, ReadError::NoData))?
        .ok_or_else(|| ReadError::format("entry file too large"))?;
    let (key, stream0, stream1) = split_entry(&bytes).map_err(ReadError::format)?;
    let org =
        super::body::usage_key_org(key).ok_or_else(|| ReadError::format("not a usage key"))?;
    Candidate::from_streams(stream0, stream1, modified_ms(&meta), OrgTag::of(org))
}

struct Listed {
    name: String,
    modified_ms: i64,
    len: u64,
}

fn list(dir: &Path) -> ReadResult<Vec<Listed>> {
    let entries = fs::read_dir(dir).map_err(|e| ReadError::from_io(&e, ReadError::NotInstalled))?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !is_entry_name(name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        out.push(Listed {
            name: name.to_owned(),
            modified_ms: modified_ms(&meta),
            len: meta.len(),
        });
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.modified_ms));
    Ok(out)
}

/// Newest entry files first: skips files older than 7 days or over 1 MiB, reads only headers and
/// keys, stops after 4000 reads, and keeps every valid usage entry (Desktop keeps one per query
/// variant); the caller picks the newest `Date`, since a file's modification time can be newer
/// than the response it holds.
fn search(dir: &Path) -> ReadResult<(Vec<Remembered>, Vec<ReadResult<Candidate>>)> {
    let cutoff = now_ms() - SEARCH_MAX_AGE_MS;
    let mut reads = 0usize;
    let mut found = Vec::new();
    let mut results = Vec::new();
    let mut failures = Vec::new();
    for file in list(dir)? {
        if file.modified_ms < cutoff || reads >= SEARCH_MAX_READS {
            break;
        }
        if file.len > MAX_FILE {
            continue;
        }
        reads += 1;
        let path = dir.join(&file.name);
        let Some(key) = read_key(&path) else {
            continue;
        };
        if !super::body::is_usage_key(&key) {
            continue;
        }
        match read_entry(&path) {
            Ok(candidate) => {
                results.push(Ok(candidate.clone()));
                found.push(Remembered {
                    name: file.name,
                    modified_ms: file.modified_ms,
                    len: file.len,
                    candidate,
                });
            }
            Err(error) => failures.push(Err(error)),
        }
    }
    if found.is_empty() {
        return Ok((Vec::new(), failures));
    }
    Ok((found, results))
}

/// Re-checks remembered entries; `None` when one vanished or none is remembered.
fn quick_read(dir: &Path, remembered: &mut [Remembered]) -> Option<Vec<ReadResult<Candidate>>> {
    if remembered.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for entry in remembered.iter_mut() {
        let path = dir.join(&entry.name);
        let meta = fs::metadata(&path).ok()?;
        let (modified, len) = (modified_ms(&meta), meta.len());
        if modified != entry.modified_ms || len != entry.len {
            let candidate = read_entry(&path).ok()?;
            entry.modified_ms = modified;
            entry.len = len;
            entry.candidate = candidate;
        }
        out.push(Ok(entry.candidate.clone()));
    }
    Some(out)
}

pub(crate) fn read(
    dir: &Path,
    state: &mut State,
    full: bool,
) -> ReadResult<Vec<ReadResult<Candidate>>> {
    if !full {
        if let Some(found) = quick_read(dir, &mut state.remembered) {
            return Ok(found);
        }
    }
    match search(dir) {
        Ok((remembered, results)) => {
            state.remembered = remembered;
            Ok(results)
        }
        Err(error) => {
            state.clear();
            Err(error)
        }
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use super::*;

    /// Builds an entry file; `sha256` adds the optional key hash before EOF0.
    pub fn entry_file(key: &str, stream0: &[u8], stream1: &[u8], sha256: bool) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&HEADER_MAGIC.to_le_bytes());
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(key.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(stream1);
        push_eof(&mut out, 1, stream1.len());
        out.extend_from_slice(stream0);
        if sha256 {
            out.extend_from_slice(&[0xAB; SHA256]);
        }
        push_eof(
            &mut out,
            if sha256 { 1 | FLAG_KEY_SHA256 } else { 1 },
            stream0.len(),
        );
        out
    }

    fn push_eof(out: &mut Vec<u8>, flags: u32, size: usize) {
        out.extend_from_slice(&EOF_MAGIC.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::entry_file;
    use super::*;

    #[test]
    fn entry_names() {
        assert!(is_entry_name("383706cf5aea4bcc_0"));
        assert!(!is_entry_name("383706cf5aea4bcc_1"));
        assert!(!is_entry_name("383706CF5AEA4BCC_0"));
        assert!(!is_entry_name("index"));
    }

    #[test]
    fn split_valid_and_with_hash() {
        for sha in [false, true] {
            let file = entry_file("1/0/k", b"info", b"body!", sha);
            let (key, s0, s1) = split_entry(&file).unwrap();
            assert_eq!((key, s0, s1), ("1/0/k", &b"info"[..], &b"body!"[..]));
        }
    }

    #[test]
    fn split_rejects_damage() {
        let file = entry_file("1/0/k", b"info", b"body!", false);
        let mut bad = file.clone();
        bad[0] ^= 1;
        assert_eq!(split_entry(&bad).err(), Some("bad header magic"));
        let mut bad = file.clone();
        bad[8] = 4;
        assert_eq!(split_entry(&bad).err(), Some("unknown entry version"));
        let n = file.len();
        let mut bad = file.clone();
        bad[n - 8..n - 4].copy_from_slice(&9999u32.to_le_bytes());
        assert!(split_entry(&bad).is_err());
        for cut in [0, 10, 30, n / 2, n - 1] {
            assert!(split_entry(&file[..cut]).is_err(), "truncated at {cut}");
        }
        let mut bad = file;
        bad[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(split_entry(&bad).is_err());
    }
}
