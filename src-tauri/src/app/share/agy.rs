//! Antigravity planner metadata only. Skip prompt and response fields by their wire lengths.
use super::{Response, Scan, Tokens};
use agentcd_core::SourceId;
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Default)]
struct Fields {
    numbers: HashMap<u64, u64>,
    bytes: HashMap<u64, Vec<u8>>,
    indices: Vec<i64>,
}

fn varint(r: &mut impl Read) -> Option<u64> {
    let mut n = 0;
    for shift in (0..70).step_by(7) {
        let mut one = [0];
        r.read_exact(&mut one).ok()?;
        if shift == 63 && one[0] > 1 {
            return None;
        }
        n |= u64::from(one[0] & 127) << shift;
        if one[0] < 128 {
            return Some(n);
        }
    }
    None
}

fn fields(
    r: &mut (impl Read + Seek),
    end: u64,
    wanted: &[u64],
    generation: bool,
) -> Option<Fields> {
    let mut result = Fields::default();
    for _ in 0..4096 {
        let pos = r.stream_position().ok()?;
        if pos == end {
            return Some(result);
        }
        if pos > end {
            return None;
        }
        let key = varint(r)?;
        let id = key >> 3;
        if id == 0 {
            return None;
        }
        let size = match key & 7 {
            0 => {
                let value = varint(r)?;
                if generation && id == 2 {
                    result.indices.push(value as i64);
                }
                result.numbers.insert(id, value);
                continue;
            }
            1 => 8,
            2 => varint(r)?,
            5 => 4,
            _ => return None,
        };
        let next = r.stream_position().ok()?.checked_add(size)?;
        if next > end {
            return None;
        }
        if key & 7 == 2 && wanted.contains(&id) {
            if generation && id == 1 {
                let nested = fields(r, next, &[19, 21], false)?;
                result.bytes = nested.bytes;
            } else if generation && id == 2 {
                if size > 65536 {
                    return None;
                }
                while r.stream_position().ok()? < next {
                    result.indices.push(varint(r)? as i64);
                }
            } else if size <= 65536 {
                let mut bytes = vec![0; size as usize];
                r.read_exact(&mut bytes).ok()?;
                result.bytes.insert(id, bytes);
            }
        }
        r.seek(SeekFrom::Start(next)).ok()?;
    }
    None
}

impl Fields {
    fn read(data: &[u8], wanted: &[u64]) -> Option<Self> {
        fields(&mut Cursor::new(data), data.len() as u64, wanted, false)
    }
    fn num(&self, id: u64) -> u64 {
        self.numbers.get(&id).copied().unwrap_or(0)
    }
    fn text(&self, id: u64) -> Option<&str> {
        std::str::from_utf8(self.bytes.get(&id)?)
            .ok()
            .filter(|s| !s.is_empty() && s.len() <= 256)
    }
    fn time(&self, id: u64) -> Option<i64> {
        let t = Self::read(self.bytes.get(&id)?, &[])?;
        let secs = i64::try_from(t.num(1)).ok()?;
        if secs <= 0 {
            return None;
        }
        secs.checked_mul(1000)?
            .checked_add((t.num(2) % 1_000_000_000 / 1_000_000) as i64)
    }
}

fn models(db: &Connection) -> rusqlite::Result<HashMap<i64, String>> {
    let mut result = HashMap::new();
    let mut stmt = db.prepare("SELECT rowid FROM gen_metadata WHERE typeof(data)='blob' AND length(data) BETWEEN 1 AND 67108864 ORDER BY idx, rowid")?;
    for row in stmt.query_map([], |r| r.get::<_, i64>(0))? {
        let mut blob = db.blob_open("main", "gen_metadata", "data", row?, true)?;
        let len = blob.len() as u64;
        if let Some(g) = fields(&mut blob, len, &[1, 2], true) {
            if let Some(model) = g.text(19).or_else(|| g.text(21)) {
                for index in &g.indices {
                    result.entry(*index).or_insert_with(|| model.to_string());
                }
            }
        }
    }
    Ok(result)
}

fn read(path: &Path, id: &str, scan: &mut Scan) -> rusqlite::Result<()> {
    let mut uri =
        url::Url::from_file_path(path).map_err(|_| rusqlite::Error::InvalidPath(path.into()))?;
    uri.set_query(Some("mode=ro&immutable=1"));
    let db = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    db.pragma_update(None, "trusted_schema", false)?;
    let mut stmt = db.prepare("SELECT idx, status, metadata FROM steps WHERE step_type=15 AND status NOT IN (1,2,8,9,11) AND length(metadata)<=1048576 ORDER BY idx,rowid")?;
    let models = models(&db).unwrap_or_default();
    let created = db
        .query_row(
            "SELECT data FROM trajectory_metadata_blob WHERE length(data)<=1048576 LIMIT 1",
            [],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .ok()
        .and_then(|data| Fields::read(&data, &[2]))
        .and_then(|f| f.time(2));
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if scan.cancelled() {
            break;
        }
        let (idx, status, bytes): (i64, i64, Vec<u8>) = (row.get(0)?, row.get(1)?, row.get(2)?);
        let Some(meta) = Fields::read(&bytes, &[1, 6, 7, 8, 9, 22, 32]) else {
            scan.partial = true;
            continue;
        };
        let Some(u) = meta
            .bytes
            .get(&9)
            .and_then(|data| Fields::read(data, &[7, 11, 13]))
        else {
            continue;
        };
        if [2, 3, 5, 9, 10].iter().any(|&i| u.num(i) > 10_000_000) {
            scan.partial = true;
            continue;
        }
        let start = meta.time(1);
        if start.zip(created).is_some_and(|(s, c)| s < c - 2000) {
            continue;
        }
        let finished = [7, 22, 8].into_iter().find_map(|f| meta.time(f));
        let Some(end) =
            finished.or_else(|| [1, 6, 32].into_iter().filter_map(|f| meta.time(f)).max())
        else {
            continue;
        };
        let key = u
            .text(11)
            .or_else(|| u.text(7))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{id}:{idx}"));
        scan.count(
            SourceId::Antigravity,
            key,
            Response {
                end,
                start: start.filter(|_| finished.is_some() && !matches!(status, 6 | 7 | 12)),
                tokens: Tokens {
                    input: u.num(2) + u.num(5),
                    cached: u.num(5),
                    output: if u.num(3) > 0 {
                        u.num(3)
                    } else {
                        u.num(9) + u.num(10)
                    },
                    ..Tokens::default()
                },
                model: models.get(&idx).cloned().unwrap_or_default(),
                tier: u.text(13).unwrap_or_default().to_ascii_lowercase(),
            },
        );
    }
    Ok(())
}

pub(super) fn walk(dir: &Path, scan: &mut Scan) {
    if dir.is_symlink() || scan.cancelled() {
        return;
    }
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) => {
            scan.partial |= e.kind() != std::io::ErrorKind::NotFound;
            return;
        }
    };
    for entry in files.flatten() {
        if scan.cancelled() {
            break;
        }
        let path = entry.path();
        let Some(id) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix(".db"))
        else {
            continue;
        };
        if !entry.file_type().is_ok_and(|t| t.is_file())
            || id.len() != 36
            || !id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            continue;
        }
        // Immutable SQLite does not touch the other app's shared-memory file or replay a live WAL.
        let wal = path.with_extension("db-wal");
        let pending = wal.metadata().is_ok_and(|m| m.len() > 32);
        if !scan.recent(&path) && !(pending && scan.recent(&wal)) {
            continue;
        }
        scan.partial |= pending;
        if read(&path, id, scan).is_err() {
            scan.partial = true
        }
        scan.progress();
    }
}
