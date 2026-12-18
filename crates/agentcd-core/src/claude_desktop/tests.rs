use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::json;

use super::blockfile::fixture::{self as bf, Cache};
use super::cadence::OrgTag;
use super::simple_cache::fixture::entry_file;
use super::*;
use crate::model::WindowKind;

const DATE_OLD: &str = "Fri, 27 Nov 2026 12:00:00 GMT";
const DATE_NEW: &str = "Fri, 27 Nov 2026 13:55:00 GMT";
const DATE_NEW_MS: i64 = 1_795_787_700_000;

fn usage_body(seven: f64, fable: f64) -> Vec<u8> {
    json!({
        "five_hour": null,
        "seven_day": {"utilization": seven, "resets_at": "2026-12-03T21:00:00.123456+00:00"},
        "seven_day_opus": null,
        "seven_day_sonnet": null,
        "limits": [
            {"kind": "weekly_all", "percent": seven, "resets_at": "2026-12-03T21:00:00+00:00", "scope": null},
            {"kind": "weekly_scoped", "percent": fable, "resets_at": "2026-12-03T21:00:00+00:00",
             "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}}
        ],
        "extra_usage": {"is_enabled": false}
    })
    .to_string()
    .into_bytes()
}

fn zstd(data: &[u8]) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(data, ruzstd::encoding::CompressionLevel::Fastest)
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut enc, data).unwrap();
    enc.finish().unwrap()
}

fn info(date: &str, encoding: &str) -> Vec<u8> {
    bf::response_info(200, Some(date), Some(encoding))
}

fn read_full(dir: &Path) -> ReadResult<Snapshot> {
    ClaudeDesktopReader::new(dir).read(ScanMode::Full)
}

#[test]
fn missing_and_empty_folders() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        read_full(&tmp.path().join("nope")),
        Err(ReadError::NotInstalled)
    );
    assert_eq!(read_full(tmp.path()), Err(ReadError::NoData));
    assert!(ClaudeDesktopReader::new(tmp.path().join("nope"))
        .fingerprint()
        .is_none());
}

#[test]
fn history_alone_and_alongside_an_http_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Cache/Cache_Data");
    let mut reader = ClaudeDesktopReader::new(&dir);
    let file = tmp.path().join("plan-usage-history.json");
    let write_sample = |t: i64| {
        fs::write(
            &file,
            json!({"version":2, "samples":[
                {"t":t, "u":{"sd":10}},
                {"t":t-1000, "u":{"sd":50,"fh":70}}
            ]})
            .to_string(),
        )
        .unwrap();
    };
    assert!(reader.fingerprint().is_none());
    write_sample(DATE_NEW_MS);
    assert!(reader.fingerprint().is_some());
    let s = reader.read(ScanMode::Full).unwrap();
    assert_eq!(s.windows.len(), 1);
    assert_eq!(s.windows[0].used_percent, 10.0);
    assert_eq!(s.observed_ms, DATE_NEW_MS);

    fs::create_dir_all(&dir).unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &info(DATE_NEW, "identity"),
        &usage_body(15.0, 1.0),
        0,
    );
    cache.write(&dir);
    let full = reader.read(ScanMode::Quick).unwrap();
    assert_eq!(full.windows.len(), 2);
    assert!(full.windows[0].resets_at_ms.is_some());
    write_sample(DATE_NEW_MS + 250);
    assert_eq!(reader.read(ScanMode::Quick).unwrap(), full);
    write_sample(DATE_NEW_MS + 1000);
    assert_eq!(reader.read(ScanMode::Quick).unwrap().windows.len(), 1);
    fs::write(&file, b"{").unwrap();
    assert_eq!(reader.read(ScanMode::Full).unwrap(), full);
}

#[test]
fn history_keeps_the_cached_weekly_reset_until_usage_falls() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Cache/Cache_Data");
    fs::create_dir_all(&dir).unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &info(DATE_NEW, "identity"),
        &usage_body(15.0, 1.0),
        0,
    );
    cache.write(&dir);
    let file = tmp.path().join("plan-usage-history.json");
    let later = DATE_NEW_MS + 3_600_000;
    let write = |org: &str, used: u32| {
        fs::write(
            &file,
            json!({"version":2, "samples":[
                {"t":DATE_NEW_MS, "org":org, "u":{"sd":15}},
                {"t":later, "org":org, "u":{"sd":used}}
            ]})
            .to_string(),
        )
        .unwrap();
    };
    write(bf::ORG, 18);
    let mut reader = ClaudeDesktopReader::new(&dir);
    let s = reader.read(ScanMode::Full).unwrap();
    assert_eq!(s.observed_ms, later);
    assert_eq!(s.windows[0].used_percent, 18.0);
    assert_eq!(s.windows[0].resets_at_ms, Some(1_796_331_600_123));
    assert!(!s.windows[0].reset_estimated);
    write("another-org", 18);
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].resets_at_ms,
        None
    );
    write(bf::ORG, 0);
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].resets_at_ms,
        None
    );
}

#[test]
fn an_older_cache_entry_lends_its_weekly_reset_to_the_newest() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Cache/Cache_Data");
    fs::create_dir_all(&dir).unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &info(DATE_OLD, "identity"),
        &usage_body(15.0, 1.0),
        0,
    );
    let unset = json!({"five_hour": null, "seven_day": {"utilization": 16.0, "resets_at": null}});
    cache.add(
        &bf::key("?skip_spend=1"),
        &info(DATE_NEW, "identity"),
        unset.to_string().as_bytes(),
        0,
    );
    cache.write(&dir);
    let s = read_full(&dir).unwrap();
    assert_eq!(s.observed_ms, DATE_NEW_MS);
    assert_eq!(s.windows[0].used_percent, 16.0);
    assert_eq!(s.windows[0].resets_at_ms, Some(1_796_331_600_123));
    assert!(!s.windows[0].reset_estimated);
}

#[test]
fn history_projects_the_weekly_reset_of_an_older_reading() {
    const H: i64 = 3_600_000;
    // Thursday 2026-10-01 21:00 UTC, ten weeks before the reset the history saw.
    let reset = 1_790_888_400_319;
    let seen = reset + 10 * cadence::WEEK_MS;
    let at = seen + 9 * H;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Cache/Cache_Data");
    fs::write(
        tmp.path().join("plan-usage-history.json"),
        json!({"version":2, "samples":[
            {"t":seen - 2 * H, "org":"org-a", "u":{"sd":95}},
            {"t":seen + 8 * H, "org":"org-a", "u":{"sd":0}},
            {"t":at, "org":"org-a", "u":{"sd":2}}
        ]})
        .to_string(),
    )
    .unwrap();
    let mut reader = ClaudeDesktopReader::new(&dir);
    let s = reader.read(ScanMode::Full).unwrap();
    assert_eq!(s.windows[0].resets_at_ms, None);
    assert!(!serde_json::to_string(&s)
        .unwrap()
        .contains("resetEstimated"));
    let anchor = WeeklyAnchor {
        resets_at_ms: reset,
        observed_ms: reset - 5 * 24 * H,
        org: OrgTag::of("ORG-A"),
    };
    reader.set_weekly_anchor(Some(anchor));
    let s = reader.read(ScanMode::Full).unwrap();
    assert_eq!(s.observed_ms, at);
    assert_eq!(
        s.windows[0].resets_at_ms,
        Some(reset + 11 * cadence::WEEK_MS)
    );
    assert!(s.windows[0].reset_estimated);
    assert!(serde_json::to_string(&s)
        .unwrap()
        .contains("\"resetEstimated\":true"));
    reader.set_weekly_anchor(Some(WeeklyAnchor {
        org: OrgTag::of("org-b"),
        ..anchor
    }));
    assert_eq!(
        reader.read(ScanMode::Full).unwrap().windows[0].resets_at_ms,
        None
    );
}

#[test]
fn blockfile_zstd_entry() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key("?skip_spend=1"),
        &info(DATE_NEW, "zstd"),
        &zstd(&usage_body(17.0, 0.0)),
        0,
    );
    cache.add(
        "1/0/https://claude.ai/api/bootstrap",
        &info(DATE_NEW, "identity"),
        b"{}",
        0,
    );
    cache.write(tmp.path());
    assert_eq!(detect_backend(tmp.path()), Some(Backend::Blockfile));
    let s = read_full(tmp.path()).unwrap();
    assert_eq!(
        (s.source, s.origin, s.observed_ms),
        (SourceId::Claude, Origin::ClaudeDesktopCache, DATE_NEW_MS)
    );
    assert_eq!(s.windows.len(), 2, "five_hour null is absent");
    assert_eq!(
        (s.windows[0].kind, s.windows[0].used_percent),
        (WindowKind::SevenDay, 17.0)
    );
    assert_eq!(s.windows[0].resets_at_ms, Some(1_796_331_600_123));
    assert_eq!(
        (s.windows[1].kind, s.windows[1].name.as_deref()),
        (WindowKind::ModelWeek, Some("Fable"))
    );
}

#[test]
fn blockfile_newest_date_wins_and_bad_entries_are_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key("?skip_spend=1"),
        &info(DATE_OLD, "zstd"),
        &zstd(&usage_body(10.0, 1.0)),
        0,
    );
    cache.add(
        &bf::key("?at_wall=1&skip_spend=1"),
        &info(DATE_NEW, "gzip"),
        &gzip(&usage_body(20.0, 2.0)),
        0,
    );
    cache.add(
        &bf::key("?cedar_ember=1"),
        &bf::response_info(500, Some(DATE_NEW), None),
        b"{}",
        0,
    );
    cache.add(
        &bf::key("?x=1"),
        &info("Fri, 27 Nov 2026 23:00:00 GMT", "compress"),
        b"zz",
        0,
    );
    cache.add(
        &bf::key("?y=1"),
        &info("Fri, 27 Nov 2026 23:30:00 GMT", "identity"),
        &usage_body(99.0, 99.0),
        2,
    );
    cache.write(tmp.path());
    let s = read_full(tmp.path()).unwrap();
    assert_eq!(s.observed_ms, DATE_NEW_MS);
    assert_eq!(s.windows[0].used_percent, 20.0);
}

#[test]
fn blockfile_only_bad_entries_is_a_format_error() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &bf::response_info(404, Some(DATE_NEW), None),
        b"{}",
        0,
    );
    cache.write(tmp.path());
    assert!(matches!(read_full(tmp.path()), Err(ReadError::Format(_))));
}

#[test]
fn blockfile_missing_date_uses_file_time() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &bf::response_info(200, None, None),
        &usage_body(5.0, 0.0),
        0,
    );
    cache.write(tmp.path());
    let s = read_full(tmp.path()).unwrap();
    let mtime = crate::fsutil::modified_ms(&fs::metadata(tmp.path().join("data_2")).unwrap());
    assert_eq!(s.observed_ms, mtime);
}

#[test]
fn blockfile_external_body_file() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    let info = info(DATE_NEW, "identity");
    let body = usage_body(33.0, 4.0);
    let a0 = cache.put_data(&info);
    let a1 = 0x8000_0000 | 0x00_0abc;
    let e = bf::entry(
        &bf::key(""),
        [info.len() as i32, body.len() as i32],
        [a0, a1],
        0,
    );
    cache.data1.put(3, &e);
    cache.write(tmp.path());
    fs::write(tmp.path().join("f_000abc"), &body).unwrap();
    assert_eq!(read_full(tmp.path()).unwrap().windows[0].used_percent, 33.0);
    fs::write(tmp.path().join("f_000abc"), &body[..10]).unwrap();
    assert!(read_full(tmp.path()).is_err(), "short external file");
}

#[test]
fn blockfile_wrong_magic_and_truncation() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &info(DATE_NEW, "zstd"),
        &zstd(&usage_body(1.0, 1.0)),
        0,
    );
    cache.write(tmp.path());

    let data1 = fs::read(tmp.path().join("data_1")).unwrap();
    let mut bad = data1.clone();
    bad[0] ^= 0xff;
    fs::write(tmp.path().join("data_1"), &bad).unwrap();
    assert!(matches!(read_full(tmp.path()), Err(ReadError::Format(_))));
    fs::write(tmp.path().join("data_1"), &data1).unwrap();

    let index = fs::read(tmp.path().join("index")).unwrap();
    fs::write(tmp.path().join("index"), b"\0\0\0\0\0\0\0\0").unwrap();
    assert!(matches!(read_full(tmp.path()), Err(ReadError::Format(_))));
    fs::write(tmp.path().join("index"), &index).unwrap();

    let data2 = fs::read(tmp.path().join("data_2")).unwrap();
    fs::write(tmp.path().join("data_2"), &data2[..8192 + 100]).unwrap();
    assert!(
        read_full(tmp.path()).is_err(),
        "body block outside a truncated data_2"
    );
    fs::write(tmp.path().join("data_2"), &data2[..100]).unwrap();
    assert!(read_full(tmp.path()).is_err());
    fs::write(tmp.path().join("data_2"), &data2).unwrap();

    fs::write(tmp.path().join("data_1"), &data1[..8192 + 200]).unwrap();
    assert!(read_full(tmp.path()).is_err(), "entry cut in half");
    fs::write(tmp.path().join("data_1"), &data1).unwrap();
    assert!(read_full(tmp.path()).is_ok());
}

#[test]
fn blockfile_oversize_body_is_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    let info = info(DATE_NEW, "identity");
    let a0 = cache.put_data(&info);
    let a1 = 0x8000_0000 | 0x00_0001;
    let e = bf::entry(&bf::key(""), [info.len() as i32, 2 << 20], [a0, a1], 0);
    cache.data1.put(3, &e);
    cache.write(tmp.path());
    fs::write(tmp.path().join("f_000001"), vec![b' '; 2 << 20]).unwrap();
    assert!(matches!(read_full(tmp.path()), Err(ReadError::Format(_))));
}

#[test]
fn blockfile_quick_reads_and_rescan() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    let first = cache.add(
        &bf::key("?a=1"),
        &info(DATE_NEW, "zstd"),
        &zstd(&usage_body(40.0, 0.0)),
        0,
    );
    cache.write(tmp.path());
    let mut reader = ClaudeDesktopReader::new(tmp.path());
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].used_percent,
        40.0
    );
    let before = reader.fingerprint();
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].used_percent,
        40.0
    );
    assert_eq!(reader.fingerprint(), before);

    // The remembered entry is doomed and a new one appears elsewhere: quick read rescans.
    let mut doomed = bf::entry(&bf::key("?a=1"), [0, 0], [0, 0], 2);
    doomed.resize(256, 0);
    cache.data1.blocks[first * 256..first * 256 + 256].copy_from_slice(&doomed);
    cache.add(
        &bf::key("?b=1"),
        &info(DATE_OLD, "zstd"),
        &zstd(&usage_body(55.0, 0.0)),
        0,
    );
    cache.write(tmp.path());
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].used_percent,
        55.0
    );
}

#[test]
fn blockfile_garbage_never_panics() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cache = Cache::new();
    cache.add(
        &bf::key(""),
        &info(DATE_NEW, "zstd"),
        &zstd(&usage_body(1.0, 1.0)),
        0,
    );
    cache.write(tmp.path());
    let data1 = fs::read(tmp.path().join("data_1")).unwrap();
    let mut seed = 0x2545_f491_u32;
    for round in 0..40 {
        let mut noisy = data1.clone();
        for _ in 0..200 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let at = 8192 + (seed as usize % (noisy.len() - 8192));
            noisy[at] = (seed >> 8) as u8;
        }
        if round % 2 == 0 {
            let needle = b"claude.ai/api/organizations/";
            for b in 0..noisy.len().saturating_sub(8192) / 256 {
                let at = 8192 + b * 256 + 96;
                if b % 3 == 0 && at + needle.len() < noisy.len() {
                    noisy[at..at + needle.len()].copy_from_slice(needle);
                    noisy[8192 + b * 256 + 32..8192 + b * 256 + 36]
                        .copy_from_slice(&(seed % 2000).to_le_bytes());
                }
            }
        }
        fs::write(tmp.path().join("data_1"), &noisy).unwrap();
        let _ = read_full(tmp.path());
    }
}

fn set_mtime(path: &Path, ago: Duration) {
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - ago).unwrap();
}

#[test]
fn simple_cache_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let write = |name: &str, key: &str, date: &str, body: &[u8], sha: bool, ago_s: u64| {
        let path = dir.join(name);
        fs::write(
            &path,
            entry_file(key, &info(date, "zstd"), &zstd(body), sha),
        )
        .unwrap();
        set_mtime(&path, Duration::from_secs(ago_s));
    };
    write(
        "1111111111111111_0",
        &bf::key("?skip_spend=1"),
        DATE_NEW,
        &usage_body(61.0, 7.0),
        true,
        60,
    );
    write(
        "2222222222222222_0",
        &bf::key("?old=1"),
        DATE_OLD,
        &usage_body(1.0, 1.0),
        false,
        8 * 86_400,
    );
    write(
        "3333333333333333_0",
        "1/0/https://claude.ai/api/other",
        DATE_NEW,
        b"{}",
        false,
        1,
    );
    let mut damaged = entry_file(&bf::key("?x=1"), &info(DATE_NEW, "zstd"), b"zz", false);
    damaged[0] ^= 1;
    fs::write(dir.join("4444444444444444_0"), damaged).unwrap();
    fs::write(dir.join("5555555555555555_0"), vec![0u8; (1 << 20) + 1]).unwrap();
    assert_eq!(detect_backend(dir), Some(Backend::SimpleCache));

    let mut reader = ClaudeDesktopReader::new(dir);
    let s = reader.read(ScanMode::Full).unwrap();
    assert_eq!(
        (s.observed_ms, s.windows[0].used_percent),
        (DATE_NEW_MS, 61.0)
    );
    let fp = reader.fingerprint().unwrap();
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].used_percent,
        61.0
    );

    write(
        "1111111111111111_0",
        &bf::key("?skip_spend=1"),
        DATE_NEW,
        &usage_body(62.0, 7.0),
        false,
        0,
    );
    assert_ne!(reader.fingerprint().unwrap(), fp);
    assert_eq!(
        reader.read(ScanMode::Quick).unwrap().windows[0].used_percent,
        62.0
    );

    fs::remove_file(dir.join("1111111111111111_0")).unwrap();
    assert_eq!(
        reader.read(ScanMode::Quick),
        Err(ReadError::NoData),
        "old entries are not searched"
    );
}

#[test]
fn simple_cache_newest_date_wins_over_newest_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let write = |name: &str, query: &str, date: &str, used: f64, ago_s: u64| {
        let path = dir.join(name);
        fs::write(
            &path,
            entry_file(
                &bf::key(query),
                &info(date, "zstd"),
                &zstd(&usage_body(used, 1.0)),
                false,
            ),
        )
        .unwrap();
        set_mtime(&path, Duration::from_secs(ago_s));
    };
    // The most recently touched file holds the older response.
    write("aaaaaaaaaaaaaaaa_0", "?skip_spend=1", DATE_OLD, 10.0, 5);
    write("bbbbbbbbbbbbbbbb_0", "?via=plan", DATE_NEW, 70.0, 60);
    let s = ClaudeDesktopReader::new(dir).read(ScanMode::Full).unwrap();
    assert_eq!(
        (s.observed_ms, s.windows[0].used_percent),
        (DATE_NEW_MS, 70.0)
    );
}

#[test]
fn simple_cache_non_200_is_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("aaaaaaaaaaaaaaaa_0");
    fs::write(
        &path,
        entry_file(
            &bf::key(""),
            &bf::response_info(429, Some(DATE_NEW), None),
            b"{}",
            false,
        ),
    )
    .unwrap();
    assert!(matches!(read_full(tmp.path()), Err(ReadError::Format(_))));
}
