//! Chromium's blockfile HTTP cache (Claude Desktop on Windows): `index`, `data_0..n` block
//! files and `f_xxxxxx` external files. Entries are 256-byte `EntryStore` records in `data_1`
//! (and the 256-byte files chained after it); stream 0 holds the response info, stream 1 the body.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::cadence::OrgTag;
use super::Candidate;
use crate::error::{ReadError, ReadResult};
use crate::fsutil::{find, i32_le, modified_ms, read_at, u16_le, u32_le};

const INDEX_MAGIC: u32 = 0xC103_CAC3;
const BLOCK_MAGIC: u32 = 0xC104_CAC3;
const BLOCK_HEADER: usize = 8192;
const BITMAP_OFFSET: usize = 80;
const MAX_BLOCKS: usize = (BLOCK_HEADER - BITMAP_OFFSET) * 8;
const ENTRY_BLOCK: usize = 256;
const KEY_OFFSET: usize = 96;
const MAX_INLINE_KEY: usize = 4 * ENTRY_BLOCK - KEY_OFFSET - 1;
const MAX_STREAM0: usize = 64 * 1024;
const MAX_CHAIN: usize = 64;
const ENTRY_NORMAL: i32 = 0;
const KEY_NEEDLE: &[u8] = b"claude.ai/api/organizations/";

/// Where a usage entry was found: block file number and block index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct EntryLoc {
    pub file: u32,
    pub block: usize,
}

/// Remembered entry locations, so repeated reads skip the scan.
#[derive(Debug, Default)]
pub(crate) struct State {
    remembered: Vec<EntryLoc>,
}

impl State {
    pub fn clear(&mut self) {
        self.remembered.clear();
    }
}

/// Chromium's `base::PersistentHash` (Paul Hsieh's SuperFastHash), used for `EntryStore`
/// self-hashes and key hashes.
pub(crate) fn super_fast_hash(data: &[u8]) -> u32 {
    if data.is_empty() {
        return 0;
    }
    let get16 = |at: usize| u32::from(data[at]) | (u32::from(data[at + 1]) << 8);
    let mut hash = data.len() as u32;
    let rem = data.len() & 3;
    let mut at = 0;
    for _ in 0..data.len() >> 2 {
        hash = hash.wrapping_add(get16(at));
        let tmp = (get16(at + 2) << 11) ^ hash;
        hash = (hash << 16) ^ tmp;
        at += 4;
        hash = hash.wrapping_add(hash >> 11);
    }
    let signed = |b: u8| (b as i8) as i32 as u32;
    match rem {
        3 => {
            hash = hash.wrapping_add(get16(at));
            hash ^= hash << 16;
            hash ^= signed(data[at + 2]).wrapping_shl(18);
            hash = hash.wrapping_add(hash >> 11);
        }
        2 => {
            hash = hash.wrapping_add(get16(at));
            hash ^= hash << 11;
            hash = hash.wrapping_add(hash >> 17);
        }
        1 => {
            hash = hash.wrapping_add(signed(data[at]));
            hash ^= hash << 10;
            hash = hash.wrapping_add(hash >> 1);
        }
        _ => {}
    }
    hash ^= hash << 3;
    hash = hash.wrapping_add(hash >> 5);
    hash ^= hash << 4;
    hash = hash.wrapping_add(hash >> 17);
    hash ^= hash << 25;
    hash = hash.wrapping_add(hash >> 6);
    hash
}

#[derive(Debug, Clone, Copy)]
struct Addr(u32);

impl Addr {
    fn initialized(self) -> bool {
        self.0 & 0x8000_0000 != 0
    }
    fn file_type(self) -> u32 {
        (self.0 >> 28) & 7
    }
    fn num_blocks(self) -> usize {
        (((self.0 >> 24) & 3) + 1) as usize
    }
    fn file_number(self) -> u32 {
        (self.0 >> 16) & 0xff
    }
    fn start_block(self) -> usize {
        (self.0 & 0xffff) as usize
    }
    fn external_number(self) -> u32 {
        self.0 & 0x0fff_ffff
    }
}

fn block_size_of_type(file_type: u32) -> Option<usize> {
    match file_type {
        2 => Some(256),
        3 => Some(1024),
        4 => Some(4096),
        _ => None,
    }
}

struct BlockFile {
    file: File,
    path: PathBuf,
    len: u64,
    block_size: usize,
    next_file: u32,
    bitmap: Vec<u8>,
}

impl BlockFile {
    fn open(dir: &Path, number: u32) -> ReadResult<BlockFile> {
        let path = dir.join(format!("data_{number}"));
        let mut file = File::open(&path)
            .map_err(|e| ReadError::from_io(&e, ReadError::format("missing block file")))?;
        let len = file
            .metadata()
            .map_err(|e| ReadError::from_io(&e, ReadError::NoData))?
            .len();
        if len < BLOCK_HEADER as u64 {
            return Err(ReadError::format("short block file"));
        }
        let header = read_at(&mut file, 0, BLOCK_HEADER)
            .map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
        if u32_le(&header, 0) != Some(BLOCK_MAGIC) {
            return Err(ReadError::format("bad block file magic"));
        }
        let version = u32_le(&header, 4).unwrap_or(0) >> 16;
        if !(2..=3).contains(&version) {
            return Err(ReadError::format("unknown block file version"));
        }
        let this_file = u16_le(&header, 8).unwrap_or(u16::MAX);
        if u32::from(this_file) != number {
            return Err(ReadError::format("block file number mismatch"));
        }
        let next_file = u32::from(u16_le(&header, 10).unwrap_or(0));
        let block_size = match i32_le(&header, 12) {
            Some(s @ (36 | 256 | 1024 | 4096)) => s as usize,
            _ => return Err(ReadError::format("bad block size")),
        };
        Ok(BlockFile {
            file,
            path,
            len,
            block_size,
            next_file,
            bitmap: header[BITMAP_OFFSET..].to_vec(),
        })
    }

    fn allocated(&self, block: usize) -> bool {
        block < MAX_BLOCKS
            && self
                .bitmap
                .get(block / 8)
                .is_some_and(|b| b & (1 << (block % 8)) != 0)
    }

    fn block_count(&self) -> usize {
        let data = self.len.saturating_sub(BLOCK_HEADER as u64) as usize;
        (data / self.block_size).min(MAX_BLOCKS)
    }

    fn block_offset(&self, block: usize) -> u64 {
        BLOCK_HEADER as u64 + (block * self.block_size) as u64
    }

    /// All entry blocks of a 256-byte file, read at once (at most ~16.6 MB by format).
    fn read_all_blocks(&mut self) -> ReadResult<Vec<u8>> {
        let len = self.block_count() * self.block_size;
        read_at(&mut self.file, BLOCK_HEADER as u64, len)
            .map_err(|e| ReadError::from_io(&e, ReadError::NoData))
    }

    fn read_blocks(&mut self, block: usize, count: usize) -> ReadResult<Vec<u8>> {
        let count = count.min(self.block_count().saturating_sub(block));
        if count == 0 {
            return Err(ReadError::format("block outside file"));
        }
        let offset = self.block_offset(block);
        read_at(&mut self.file, offset, count * self.block_size)
            .map_err(|e| ReadError::from_io(&e, ReadError::NoData))
    }
}

/// Opened block files for one read.
struct Files<'a> {
    dir: &'a Path,
    open: HashMap<u32, BlockFile>,
}

impl<'a> Files<'a> {
    fn new(dir: &'a Path) -> Files<'a> {
        Files {
            dir,
            open: HashMap::new(),
        }
    }

    fn get(&mut self, number: u32) -> ReadResult<&mut BlockFile> {
        if !self.open.contains_key(&number) {
            let file = BlockFile::open(self.dir, number)?;
            self.open.insert(number, file);
        }
        Ok(self.open.get_mut(&number).expect("inserted above"))
    }

    /// Reads one stream; also returns the modification time of the file holding it.
    fn read_stream(&mut self, addr: Addr, size: i32, cap: usize) -> ReadResult<(Vec<u8>, i64)> {
        if size <= 0 {
            return Err(ReadError::format("empty stream"));
        }
        let size = size as usize;
        if size > cap {
            return Err(ReadError::format("stream too large"));
        }
        if !addr.initialized() {
            return Err(ReadError::format("stream address not set"));
        }
        if addr.file_type() == 0 {
            let path = self.dir.join(format!("f_{:06x}", addr.external_number()));
            let mut file = File::open(&path)
                .map_err(|e| ReadError::from_io(&e, ReadError::format("missing external file")))?;
            let meta = file
                .metadata()
                .map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
            if meta.len() < size as u64 {
                return Err(ReadError::format("external file too short"));
            }
            let mut buf = Vec::with_capacity(size);
            (&mut file)
                .take(size as u64)
                .read_to_end(&mut buf)
                .map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
            if buf.len() != size {
                return Err(ReadError::format("external file too short"));
            }
            return Ok((buf, modified_ms(&meta)));
        }
        let block_size = block_size_of_type(addr.file_type())
            .ok_or_else(|| ReadError::format("bad stream address type"))?;
        let blocks = addr.num_blocks();
        let start = addr.start_block();
        if size > blocks * block_size || start + blocks > MAX_BLOCKS {
            return Err(ReadError::format("stream outside its blocks"));
        }
        let file = self.get(addr.file_number())?;
        if file.block_size != block_size {
            return Err(ReadError::format("stream block size mismatch"));
        }
        if !(start..start + blocks).all(|b| file.allocated(b)) {
            return Err(ReadError::format("stream blocks not allocated"));
        }
        if file.block_offset(start) + size as u64 > file.len {
            return Err(ReadError::format("stream outside file"));
        }
        let offset = file.block_offset(start);
        let buf = read_at(&mut file.file, offset, size)
            .map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
        let mtime = std::fs::metadata(&file.path)
            .map(|m| modified_ms(&m))
            .unwrap_or(0);
        Ok((buf, mtime))
    }
}

/// A validated `EntryStore` of a usage entry.
struct EntryStore {
    sizes: [i32; 2],
    addrs: [Addr; 2],
    org: Option<OrgTag>,
}

/// Validates an entry record (`bytes` starts at the entry and may span up to 4 blocks).
fn parse_entry(
    bytes: &[u8],
    allocated: impl Fn(usize) -> bool,
) -> Result<EntryStore, &'static str> {
    let key_len = i32_le(bytes, 32).ok_or("short entry")?;
    if key_len <= 0 || key_len as usize > MAX_INLINE_KEY {
        return Err("key length");
    }
    let key_len = key_len as usize;
    let key = bytes
        .get(KEY_OFFSET..KEY_OFFSET + key_len)
        .ok_or("key outside entry")?;
    let spanned = (KEY_OFFSET + key_len).div_ceil(ENTRY_BLOCK);
    if !(0..spanned).all(&allocated) {
        return Err("entry not allocated");
    }
    if i32_le(bytes, 20) != Some(ENTRY_NORMAL) {
        return Err("entry not in use");
    }
    let self_hash = u32_le(bytes, 92).ok_or("short entry")?;
    if self_hash != 0 && self_hash != super_fast_hash(&bytes[..92]) {
        return Err("entry hash");
    }
    if u32_le(bytes, 0) != Some(super_fast_hash(key)) {
        return Err("key hash");
    }
    let key = std::str::from_utf8(key).map_err(|_| "key not text")?;
    let org = super::body::usage_key_org(key).ok_or("not a usage key")?;
    let size = |i: usize| i32_le(bytes, 40 + i * 4).unwrap_or(0);
    let addr = |i: usize| Addr(u32_le(bytes, 56 + i * 4).unwrap_or(0));
    Ok(EntryStore {
        sizes: [size(0), size(1)],
        addrs: [addr(0), addr(1)],
        org: OrgTag::of(org),
    })
}

fn read_candidate(files: &mut Files<'_>, entry: &EntryStore) -> ReadResult<Candidate> {
    let (stream0, _) = files.read_stream(entry.addrs[0], entry.sizes[0], MAX_STREAM0)?;
    let (stream1, body_mtime) =
        files.read_stream(entry.addrs[1], entry.sizes[1], super::body::MAX_BODY)?;
    Candidate::from_streams(&stream0, &stream1, body_mtime, entry.org)
}

fn check_index(dir: &Path) -> ReadResult<()> {
    let mut file =
        File::open(dir.join("index")).map_err(|e| ReadError::from_io(&e, ReadError::NoData))?;
    let header = read_at(&mut file, 0, 8).map_err(|_| ReadError::format("short index"))?;
    if u32_le(&header, 0) != Some(INDEX_MAGIC) {
        return Err(ReadError::format("bad index magic"));
    }
    let version = u32_le(&header, 4).unwrap_or(0) >> 16;
    if !(2..=3).contains(&version) {
        return Err(ReadError::format("unknown index version"));
    }
    Ok(())
}

/// Every usage entry in the 256-byte block files, with its location.
fn full_scan(dir: &Path) -> ReadResult<Vec<(EntryLoc, ReadResult<Candidate>)>> {
    check_index(dir)?;
    let mut files = Files::new(dir);
    let mut found = Vec::new();
    let mut number = 1u32;
    let mut visited = Vec::new();
    while number != 0 && !visited.contains(&number) && visited.len() < MAX_CHAIN {
        visited.push(number);
        let (blocks, bitmap, next) = {
            let file = match files.get(number) {
                Ok(f) => f,
                Err(e) if number == 1 => return Err(e),
                Err(_) => break,
            };
            if file.block_size != ENTRY_BLOCK {
                if number == 1 {
                    return Err(ReadError::format("data_1 is not a 256-byte block file"));
                }
                break;
            }
            (file.read_all_blocks()?, file.bitmap.clone(), file.next_file)
        };
        let allocated = |block: usize| {
            block < MAX_BLOCKS
                && bitmap
                    .get(block / 8)
                    .is_some_and(|b| b & (1 << (block % 8)) != 0)
        };
        for block in 0..blocks.len() / ENTRY_BLOCK {
            let start = block * ENTRY_BLOCK;
            let Some(key_len) = i32_le(&blocks, start + 32) else {
                continue;
            };
            if key_len <= 0 || key_len as usize > MAX_INLINE_KEY {
                continue;
            }
            let key_end = (start + KEY_OFFSET + key_len as usize).min(blocks.len());
            if find(
                &blocks[(start + KEY_OFFSET).min(key_end)..key_end],
                KEY_NEEDLE,
            )
            .is_none()
            {
                continue;
            }
            let end = (start + 4 * ENTRY_BLOCK).min(blocks.len());
            let Ok(entry) = parse_entry(&blocks[start..end], |i| allocated(block + i)) else {
                continue;
            };
            let candidate = read_candidate(&mut files, &entry);
            found.push((
                EntryLoc {
                    file: number,
                    block,
                },
                candidate,
            ));
        }
        number = next;
    }
    Ok(found)
}

/// Re-reads remembered entries; `None` when any of them is gone (a full scan is needed).
fn quick_read(
    dir: &Path,
    remembered: &[EntryLoc],
) -> Option<Vec<(EntryLoc, ReadResult<Candidate>)>> {
    if remembered.is_empty() || check_index(dir).is_err() {
        return None;
    }
    let mut files = Files::new(dir);
    let mut found = Vec::new();
    for loc in remembered {
        let entry = {
            let file = files.get(loc.file).ok()?;
            if file.block_size != ENTRY_BLOCK {
                return None;
            }
            let bytes = file.read_blocks(loc.block, 4).ok()?;
            parse_entry(&bytes, |i| file.allocated(loc.block + i)).ok()?
        };
        let candidate = read_candidate(&mut files, &entry);
        if candidate.is_err() {
            return None;
        }
        found.push((*loc, candidate));
    }
    Some(found)
}

/// Reads the usage entries, quickly from remembered locations unless `full` or they vanished.
pub(crate) fn read(
    dir: &Path,
    state: &mut State,
    full: bool,
) -> ReadResult<Vec<ReadResult<Candidate>>> {
    if !full {
        if let Some(found) = quick_read(dir, &state.remembered) {
            return Ok(found.into_iter().map(|(_, c)| c).collect());
        }
    }
    let found = match full_scan(dir) {
        Ok(found) => found,
        Err(error) => {
            state.clear();
            return Err(error);
        }
    };
    state.remembered = found
        .iter()
        .filter(|(_, c)| c.is_ok())
        .map(|(loc, _)| *loc)
        .collect();
    Ok(found.into_iter().map(|(_, c)| c).collect())
}

/// Files whose change means the cache changed.
pub(crate) fn watched_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![dir.join("index")];
    let mut misses = 0;
    for n in 0..64 {
        let path = dir.join(format!("data_{n}"));
        if path.is_file() {
            out.push(path);
            misses = 0;
        } else {
            misses += 1;
            if n >= 4 && misses >= 2 {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod fixture {
    //! Builds a synthetic blockfile cache for tests.
    use super::*;

    pub const ORG: &str = "0b9f3d2e-1a2b-4c3d-8e9f-0123456789ab";

    pub struct BlockFileBuilder {
        pub number: u16,
        pub block_size: usize,
        pub next: u16,
        pub blocks: Vec<u8>,
        pub bitmap: Vec<u8>,
    }

    impl BlockFileBuilder {
        pub fn new(number: u16, block_size: usize, block_count: usize) -> BlockFileBuilder {
            BlockFileBuilder {
                number,
                block_size,
                next: 0,
                blocks: vec![0; block_count * block_size],
                bitmap: vec![0; BLOCK_HEADER - BITMAP_OFFSET],
            }
        }

        pub fn put(&mut self, block: usize, data: &[u8]) -> usize {
            let count = data.len().div_ceil(self.block_size).max(1);
            let at = block * self.block_size;
            self.blocks[at..at + data.len()].copy_from_slice(data);
            for b in block..block + count {
                self.bitmap[b / 8] |= 1 << (b % 8);
            }
            count
        }

        pub fn bytes(&self) -> Vec<u8> {
            let mut out = vec![0u8; BLOCK_HEADER];
            out[0..4].copy_from_slice(&BLOCK_MAGIC.to_le_bytes());
            out[4..8].copy_from_slice(&0x2_0000u32.to_le_bytes());
            out[8..10].copy_from_slice(&self.number.to_le_bytes());
            out[10..12].copy_from_slice(&self.next.to_le_bytes());
            out[12..16].copy_from_slice(&(self.block_size as i32).to_le_bytes());
            out[BITMAP_OFFSET..].copy_from_slice(&self.bitmap);
            out.extend_from_slice(&self.blocks);
            out
        }
    }

    pub fn addr(file_type: u32, file: u32, start: usize, blocks: usize) -> u32 {
        0x8000_0000
            | (file_type << 28)
            | (((blocks as u32) - 1) << 24)
            | (file << 16)
            | start as u32
    }

    pub fn entry(key: &str, sizes: [i32; 2], addrs: [u32; 2], state: i32) -> Vec<u8> {
        let mut e = vec![0u8; (KEY_OFFSET + key.len() + 1).div_ceil(ENTRY_BLOCK) * ENTRY_BLOCK];
        e[0..4].copy_from_slice(&super_fast_hash(key.as_bytes()).to_le_bytes());
        e[20..24].copy_from_slice(&state.to_le_bytes());
        e[32..36].copy_from_slice(&(key.len() as i32).to_le_bytes());
        e[40..44].copy_from_slice(&sizes[0].to_le_bytes());
        e[44..48].copy_from_slice(&sizes[1].to_le_bytes());
        e[56..60].copy_from_slice(&addrs[0].to_le_bytes());
        e[60..64].copy_from_slice(&addrs[1].to_le_bytes());
        let hash = super_fast_hash(&e[..92]);
        e[92..96].copy_from_slice(&hash.to_le_bytes());
        e[KEY_OFFSET..KEY_OFFSET + key.len()].copy_from_slice(key.as_bytes());
        e
    }

    /// A pickled `HttpResponseInfo` with the given raw headers.
    pub fn response_info(status: u16, date: Option<&str>, encoding: Option<&str>) -> Vec<u8> {
        let mut headers = format!("HTTP/1.1 {status}\0");
        if let Some(date) = date {
            headers.push_str(&format!("date:{date}\0"));
        }
        if let Some(encoding) = encoding {
            headers.push_str(&format!("content-encoding:{encoding}\0"));
        }
        headers.push_str("content-type:application/json\0\0");
        let mut out = vec![0u8; 36];
        out[4..8].copy_from_slice(&0x8A47_6D03u32.to_le_bytes());
        out.extend_from_slice(&(headers.len() as i32).to_le_bytes());
        out.extend_from_slice(headers.as_bytes());
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out.extend_from_slice(&[0u8; 24]);
        let payload = (out.len() - 4) as u32;
        out[0..4].copy_from_slice(&payload.to_le_bytes());
        out
    }

    pub fn write_index(dir: &Path) {
        let mut index = vec![0u8; 368 + 4 * 0x1000];
        index[0..4].copy_from_slice(&INDEX_MAGIC.to_le_bytes());
        index[4..8].copy_from_slice(&0x3_0000u32.to_le_bytes());
        std::fs::write(dir.join("index"), index).unwrap();
    }

    pub fn key(query: &str) -> String {
        format!("1/0/https://claude.ai/api/organizations/{ORG}/usage{query}")
    }

    /// One cache: entries in data_1, response info and bodies in data_2.
    pub struct Cache {
        pub data1: BlockFileBuilder,
        pub data2: BlockFileBuilder,
        next1: usize,
        next2: usize,
    }

    impl Cache {
        pub fn new() -> Cache {
            Cache {
                data1: BlockFileBuilder::new(1, 256, 64),
                data2: BlockFileBuilder::new(2, 1024, 64),
                next1: 3,
                next2: 0,
            }
        }

        pub fn put_data(&mut self, data: &[u8]) -> u32 {
            let start = self.next2;
            let blocks = self.data2.put(start, data);
            self.next2 += blocks;
            addr(3, 2, start, blocks)
        }

        /// Adds an entry; returns its block in data_1.
        pub fn add(&mut self, key: &str, info: &[u8], body: &[u8], state: i32) -> usize {
            let a0 = self.put_data(info);
            let a1 = self.put_data(body);
            let e = entry(key, [info.len() as i32, body.len() as i32], [a0, a1], state);
            let block = self.next1;
            self.next1 += self.data1.put(block, &e);
            block
        }

        pub fn write(&self, dir: &Path) {
            write_index(dir);
            std::fs::write(dir.join("data_0"), BlockFileBuilder::new(0, 36, 4).bytes()).unwrap();
            std::fs::write(dir.join("data_1"), self.data1.bytes()).unwrap();
            std::fs::write(dir.join("data_2"), self.data2.bytes()).unwrap();
            std::fs::write(
                dir.join("data_3"),
                BlockFileBuilder::new(3, 4096, 1).bytes(),
            )
            .unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::*;
    use super::*;

    #[test]
    fn hash_matches_chromium_vectors() {
        // Values from a JS port that verified the self-hash of 27 937 real Claude Desktop entries.
        assert_eq!(super_fast_hash(b""), 0);
        assert_eq!(super_fast_hash(b"a"), 291_415_938);
        assert_eq!(super_fast_hash(b"ab"), 1_366_002_500);
        assert_eq!(super_fast_hash(b"abc"), 3_535_673_738);
        assert_eq!(super_fast_hash(b"abcd"), 3_671_636_187);
        assert_eq!(super_fast_hash(b"hello world"), 2_794_219_650);
        assert_eq!(super_fast_hash(&[0xff, 0x80, 0x7f]), 2_040_454_279);
        assert_eq!(super_fast_hash(&[0xfe]), 2_147_133_753);
    }

    #[test]
    fn entry_validation() {
        let key = key("?skip_spend=1");
        let good = entry(&key, [10, 10], [addr(3, 2, 0, 1), addr(3, 2, 1, 1)], 0);
        assert!(parse_entry(&good, |_| true).is_ok());
        assert_eq!(
            parse_entry(&good, |_| false).err(),
            Some("entry not allocated")
        );
        let doomed = entry(&key, [10, 10], [0, 0], 2);
        assert_eq!(
            parse_entry(&doomed, |_| true).err(),
            Some("entry not in use")
        );
        let mut tampered = good.clone();
        tampered[44] ^= 1;
        assert_eq!(parse_entry(&tampered, |_| true).err(), Some("entry hash"));
        let other = entry("1/0/https://claude.ai/api/bootstrap", [1, 1], [0, 0], 0);
        assert_eq!(parse_entry(&other, |_| true).err(), Some("not a usage key"));
        assert!(parse_entry(&good[..40], |_| true).is_err());
    }

    #[test]
    fn address_decoding() {
        let a = Addr(addr(3, 2, 160, 4));
        assert!(a.initialized());
        assert_eq!(
            (
                a.file_type(),
                a.file_number(),
                a.start_block(),
                a.num_blocks()
            ),
            (3, 2, 160, 4)
        );
        let ext = Addr(0x8000_0000 | 0x1a2b);
        assert_eq!((ext.file_type(), ext.external_number()), (0, 0x1a2b));
    }
}
