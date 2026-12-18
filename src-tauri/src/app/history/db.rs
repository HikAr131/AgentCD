//! Only the history worker may own a connection.
use super::*;
use crate::app::paths;
use rusqlite::{config::DbConfig, params, Connection, OpenFlags, OptionalExtension, Transaction};
use std::{fs, path::Path};

const FILE: &str = "history.sqlite3";
const APP_ID: i64 = 0x41474344;
const SAMPLE: &str = "CREATE TABLE sample (
    source TEXT NOT NULL CHECK(source IN ('codex','claude','antigravity')),
    model_key TEXT NOT NULL CHECK(length(model_key)<=48),
    kind TEXT NOT NULL CHECK(kind IN ('fiveHour','sevenDay','modelWeek','other')),
    minutes INTEGER NOT NULL CHECK(minutes BETWEEN 0 AND 4294967295),
    observed_ms INTEGER NOT NULL CHECK(observed_ms>0),
    used_percent REAL NOT NULL CHECK(used_percent BETWEEN 0 AND 100),
    resets_at_ms INTEGER CHECK(resets_at_ms>observed_ms),
    break_before INTEGER NOT NULL CHECK(break_before IN (0,1,2)),
    PRIMARY KEY(source,model_key,kind,minutes,observed_ms)
) STRICT, WITHOUT ROWID";
const AGE: &str = "CREATE INDEX sample_age ON sample(observed_ms)";
const BOUNDARY: &str = "CREATE TABLE recording_boundary (
    source TEXT PRIMARY KEY CHECK(source IN ('codex','claude','antigravity')),
    since_ms INTEGER NOT NULL CHECK(since_ms>0)
) STRICT, WITHOUT ROWID";
const MAX_SERIES: usize = 64;
const MAX_SAMPLES: usize = 120_000;

type DbResult<T> = rusqlite::Result<T>;
const INVALID: rusqlite::Error = rusqlite::Error::InvalidQuery;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum OpenError {
    Incompatible,
    Unavailable,
}

impl From<rusqlite::Error> for OpenError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Unavailable
    }
}

fn regular(path: &Path, directory: bool) -> DbResult<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(INVALID),
    };
    if meta.file_type().is_symlink()
        || (directory && !meta.is_dir())
        || (!directory && !meta.is_file())
    {
        return Err(INVALID);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(INVALID);
        }
        if !directory {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::{
                Foundation::HANDLE,
                Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
            };
            let file = fs::File::open(path).map_err(|_| INVALID)?;
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
                .map_err(|_| INVALID)?;
            if info.nNumberOfLinks != 1 {
                return Err(INVALID);
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if !directory && meta.nlink() != 1 {
            return Err(INVALID);
        }
    }
    Ok(true)
}

fn check_path(dir: &Path) -> DbResult<bool> {
    if !paths::is_own_data_dir(dir)
        || dir
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(INVALID);
    }
    for path in dir.ancestors() {
        regular(path, true)?;
    }
    for ext in [
        "history.sqlite3-journal",
        "history.sqlite3-wal",
        "history.sqlite3-shm",
    ] {
        let exists = regular(&dir.join(ext), false)?;
        if exists && !ext.ends_with("-journal") {
            return Err(INVALID);
        }
    }
    regular(&dir.join(FILE), false)
}

fn verify(db: &Connection) -> DbResult<bool> {
    if db.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? != APP_ID
        || db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? != 1
    {
        return Err(INVALID);
    }
    let mut stmt = db.prepare("SELECT sql FROM sqlite_schema WHERE name NOT GLOB 'sqlite_*'")?;
    let mut rows = stmt.query([])?;
    let mut found = 0;
    let mut legacy = false;
    while let Some(row) = rows.next()? {
        let sql = row.get::<_, String>(0)?;
        if [SAMPLE, AGE, BOUNDARY].contains(&sql.as_str()) {
            found += 1;
        } else if sql == SAMPLE.replace("IN (0,1,2)", "IN (0,1)") {
            legacy = true;
            found += 1;
        } else {
            return Err(INVALID);
        }
    }
    if found != 3 {
        return Err(INVALID);
    }
    Ok(legacy)
}

fn kind_name(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::FiveHour => "fiveHour",
        WindowKind::SevenDay => "sevenDay",
        WindowKind::ModelWeek => "modelWeek",
        WindowKind::Other => "other",
    }
}

fn parse_kind(name: &str) -> DbResult<WindowKind> {
    [
        WindowKind::FiveHour,
        WindowKind::SevenDay,
        WindowKind::ModelWeek,
        WindowKind::Other,
    ]
    .into_iter()
    .find(|k| kind_name(*k) == name)
    .ok_or(INVALID)
}

fn sample(row: &rusqlite::Row<'_>) -> DbResult<Sample> {
    let kind: u8 = row.get(3)?;
    if kind > 2 {
        return Err(INVALID);
    }
    let sample = Sample {
        observed_ms: row.get(0)?,
        used_percent: row.get(1)?,
        resets_at_ms: row.get(2)?,
        break_before: kind != 0,
        rebase: kind == 2,
    };
    sample.valid().then_some(sample).ok_or(INVALID)
}

pub(super) struct Store {
    conn: Connection,
    dir: PathBuf,
    cutoff: i64,
}

impl Store {
    pub(super) fn open(
        dir: &Path,
        create: bool,
        now: i64,
        days: u8,
    ) -> Result<Option<Self>, OpenError> {
        let exists = check_path(dir)?;
        if !exists && !create {
            return Ok(None);
        }
        let path = dir.join(FILE);
        let staged = if !exists {
            fs::create_dir_all(dir).map_err(|_| INVALID)?;
            check_path(dir)?;
            Some(publish::Staged::create(dir).map_err(|_| INVALID)?)
        } else {
            None
        };
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mut conn = Connection::open_with_flags(
            staged.as_ref().map_or(path.as_path(), |tmp| tmp.path()),
            flags,
        )?;
        conn.busy_timeout(Duration::from_millis(150))?;
        // No load_extension feature. Keep built-in schema execution and temp files off.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
        conn.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;")?;
        let legacy = if exists {
            if conn.pragma_query_value(None, "application_id", |r| r.get::<_, i64>(0))? == APP_ID
                && conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? > 1
            {
                return Err(OpenError::Incompatible);
            }
            verify(&conn)?
        } else {
            false
        };
        let mode = conn.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get::<_, String>(0))?;
        if mode != "delete" {
            return Err(OpenError::Unavailable);
        }
        if let Some(staged) = staged {
            let tx = conn.transaction()?;
            for definition in [SAMPLE, AGE, BOUNDARY] {
                tx.execute(definition, [])?;
            }
            tx.pragma_update(None, "application_id", APP_ID)?;
            tx.pragma_update(None, "user_version", 1)?;
            boundaries(&tx, &SourceId::ALL, now)?;
            tx.commit()?;
            verify(&conn)?;
            conn.close().map_err(|_| INVALID)?;
            if check_path(dir)? || !regular(staged.path(), false)? {
                return Err(OpenError::Unavailable);
            }
            staged.publish(&path).map_err(|_| INVALID)?;
            return Self::open(dir, false, now, days)?
                .map(Some)
                .ok_or(OpenError::Unavailable);
        } else if legacy {
            // The pre-release v1 schema restricted break_before to a boolean.
            let tx = conn.transaction()?;
            tx.execute_batch("DROP INDEX sample_age; ALTER TABLE sample RENAME TO sample_legacy;")?;
            tx.execute(SAMPLE, [])?;
            tx.execute("INSERT INTO sample SELECT * FROM sample_legacy", [])?;
            tx.execute("DROP TABLE sample_legacy", [])?;
            tx.execute(AGE, [])?;
            verify(&tx)?;
            tx.commit()?;
        }
        let mut store = Self {
            conn,
            dir: dir.to_owned(),
            cutoff: 0,
        };
        store.prune(now, days)?;
        Ok(Some(store))
    }

    fn protect(&self) -> DbResult<()> {
        if !check_path(&self.dir)? {
            return Err(INVALID);
        }
        if verify(&self.conn)? {
            return Err(INVALID);
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn limit_pages(&self) {
        self.conn
            .query_row("PRAGMA max_page_count=1", [], |r| r.get::<_, i64>(0))
            .unwrap();
    }

    pub(super) fn configure(
        &mut self,
        reset: &[SourceId],
        now: i64,
        config: Config,
    ) -> DbResult<()> {
        let start = calendar_start(&Local, now, config.days).ok_or(INVALID)?;
        self.protect()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM sample WHERE observed_ms < ?1", [start])?;
        boundaries(&tx, reset, now)?;
        // A missing boundary is a paused source. No observation can recreate it.
        for source in SourceId::ALL {
            if !config.records(source) {
                tx.execute(
                    "DELETE FROM recording_boundary WHERE source=?1",
                    [source.key()],
                )?;
            }
        }
        tx.commit()?;
        self.cutoff = start;
        Ok(())
    }

    pub(super) fn prune(&mut self, now: i64, days: u8) -> DbResult<bool> {
        let start = calendar_start(&Local, now, days).ok_or(INVALID)?;
        if self.cutoff == start {
            return Ok(false);
        }
        self.protect()?;
        let n = self
            .conn
            .execute("DELETE FROM sample WHERE observed_ms < ?1", [start])?;
        self.cutoff = start;
        Ok(n > 0)
    }

    pub(super) fn clear(&mut self, ids: &[SourceId], now: i64) -> DbResult<usize> {
        self.protect()?;
        let tx = self.conn.transaction()?;
        let mut count = 0;
        for source in ids {
            count += tx.execute("DELETE FROM sample WHERE source=?1", [source.key()])?;
            tx.execute(
                "UPDATE recording_boundary SET since_ms=MAX(since_ms,?2) WHERE source=?1",
                params![source.key(), now],
            )?;
        }
        tx.commit()?;
        Ok(count)
    }

    pub(super) fn empty(&self, ids: &[SourceId]) -> DbResult<bool> {
        for source in ids {
            let count: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM sample WHERE source=?1",
                [source.key()],
                |row| row.get(0),
            )?;
            if count != 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn series(&self, source: SourceId) -> DbResult<Vec<SeriesKey>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT model_key,kind,minutes FROM sample WHERE source=?1 ORDER BY model_key,kind,minutes LIMIT ?2")?;
        let mut rows = stmt.query(params![source.key(), MAX_SERIES as i64 + 1])?;
        let mut keys = vec![];
        while let Some(r) = rows.next()? {
            let key = SeriesKey {
                source,
                model_key: r.get(0)?,
                kind: parse_kind(&r.get::<_, String>(1)?)?,
                minutes: r.get(2)?,
            };
            if !key.valid() || keys.len() >= MAX_SERIES {
                return Err(INVALID);
            }
            keys.push(key);
        }
        Ok(keys)
    }

    pub(super) fn timeline(&self, key: &SeriesKey, now: i64) -> DbResult<Timeline> {
        let mut stmt = self.conn.prepare(
            "SELECT observed_ms,used_percent,resets_at_ms,break_before FROM sample
             WHERE source=?1 AND model_key=?2 AND kind=?3 AND minutes=?4
               AND observed_ms>=?5 AND observed_ms<=?6 ORDER BY observed_ms LIMIT ?7",
        )?;
        let rows = stmt.query_map(
            params![
                key.source.key(),
                key.model_key,
                kind_name(key.kind),
                key.minutes,
                self.cutoff,
                now,
                MAX_SAMPLES as i64 + 1
            ],
            sample,
        )?;
        let data = rows.collect::<DbResult<Vec<_>>>()?;
        if data.len() > MAX_SAMPLES {
            return Err(INVALID);
        }
        Ok(Timeline::new(key.minutes, data))
    }

    pub(super) fn record(
        &mut self,
        observation: Observation,
        state: &mut Continuity,
    ) -> DbResult<bool> {
        self.protect()?;
        let tx = self.conn.transaction()?;
        let since: i64 = tx.query_row(
            "SELECT since_ms FROM recording_boundary WHERE source=?1",
            [observation.source.key()],
            |r| r.get(0),
        )?;
        if observation.started_ms <= since {
            return Ok(false);
        }
        if observation.observed_ms <= since || observation.observed_ms < self.cutoff {
            state.active.clear();
            return Ok(false);
        }
        let switched = state
            .origin
            .is_some_and(|origin| origin != observation.origin)
            || state
                .plan
                .as_ref()
                .zip(observation.plan.as_ref())
                .is_some_and(|(a, b)| a != b);
        if switched {
            state.rebased = Some(HashSet::new());
        }
        let mut active = HashSet::new();
        let mut changed = false;
        for (key, point) in observation.points {
            let rebase = state
                .rebased
                .as_ref()
                .is_some_and(|seen| !seen.contains(&key));
            let last = tx.query_row(
                "SELECT observed_ms,used_percent,resets_at_ms,break_before FROM sample
                 WHERE source=?1 AND model_key=?2 AND kind=?3 AND minutes=?4 ORDER BY observed_ms DESC LIMIT 1",
                params![key.source.key(),key.model_key,kind_name(key.kind),key.minutes],sample).optional()?;
            if let Some(previous) = last {
                // A detailed response can supersede a partial sample for the same
                // instant. Replace the whole point and never infer a delta into it.
                if previous.observed_ms == point.observed_ms
                    && previous.confirmed_reset(key.minutes).is_none()
                    && point.confirmed_reset(key.minutes).is_some()
                {
                    tx.execute(
                        "UPDATE sample SET used_percent=?6, resets_at_ms=?7, break_before=MAX(break_before,?8)
                         WHERE source=?1 AND model_key=?2 AND kind=?3 AND minutes=?4 AND observed_ms=?5",
                        params![key.source.key(),key.model_key,kind_name(key.kind),key.minutes,point.observed_ms,point.used_percent,point.resets_at_ms,if rebase {2} else {1}])?;
                    active.insert(key);
                    changed = true;
                    continue;
                }
                if previous.observed_ms >= point.observed_ms {
                    if previous.observed_ms == point.observed_ms
                        && !rebase
                        && state.active.contains(&key)
                        && (previous.confirmed_reset(key.minutes).is_some()
                            && point.confirmed_reset(key.minutes).is_none()
                            || previous.used_percent == point.used_percent
                                && previous.resets_at_ms == point.resets_at_ms)
                    {
                        active.insert(key);
                    }
                    continue;
                }
            }
            let flag = if rebase {
                2
            } else if state.active.contains(&key) {
                0
            } else {
                1
            };
            tx.execute(
                "INSERT INTO sample(source,model_key,kind,minutes,observed_ms,used_percent,resets_at_ms,break_before)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![key.source.key(),key.model_key,kind_name(key.kind),key.minutes,point.observed_ms,point.used_percent,point.resets_at_ms,flag])?;
            changed = true;
            active.insert(key);
        }
        tx.commit()?;
        if let Some(rebased) = &mut state.rebased {
            rebased.extend(active.iter().cloned());
        }
        state.active = active;
        state.origin = Some(observation.origin);
        if observation.plan.is_some() {
            state.plan = observation.plan;
        }
        Ok(changed)
    }
}

fn boundaries(tx: &Transaction<'_>, sources: &[SourceId], now: i64) -> DbResult<()> {
    for source in sources {
        tx.execute(
            "INSERT INTO recording_boundary(source,since_ms) VALUES (?1,?2)
             ON CONFLICT(source) DO UPDATE SET since_ms=MAX(since_ms,excluded.since_ms)",
            params![source.key(), now],
        )?;
    }
    Ok(())
}

#[test]
fn boolean_breaks_survive_the_transition_to_rebase_flags() {
    let owner = tempfile::tempdir().unwrap();
    let dir = owner.path().canonicalize().unwrap().join("AgentCD");
    fs::create_dir(&dir).unwrap();
    let now = now_ms();
    let mut conn = Connection::open(dir.join(FILE)).unwrap();
    let tx = conn.transaction().unwrap();
    tx.execute(&SAMPLE.replace("IN (0,1,2)", "IN (0,1)"), [])
        .unwrap();
    tx.execute(AGE, []).unwrap();
    tx.execute(BOUNDARY, []).unwrap();
    tx.pragma_update(None, "application_id", APP_ID).unwrap();
    tx.pragma_update(None, "user_version", 1).unwrap();
    boundaries(&tx, &SourceId::ALL, now - 1).unwrap();
    tx.execute(
        "INSERT INTO sample VALUES('codex','','sevenDay',10080,?1,17.0,NULL,1)",
        [now],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(conn);
    let db = Store::open(&dir, false, now, 30).unwrap().unwrap();
    assert!(!verify(&db.conn).unwrap());
    let saved = db
        .conn
        .query_row("SELECT used_percent,break_before FROM sample", [], |row| {
            Ok((row.get::<_, f64>(0)?, row.get::<_, u8>(1)?))
        })
        .unwrap();
    assert_eq!(saved, (17., 1));
    assert_eq!(
        db.conn
            .execute("UPDATE sample SET break_before=2", [])
            .unwrap(),
        1
    );
}
