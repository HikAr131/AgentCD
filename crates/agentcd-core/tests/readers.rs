//! Reader tests through the public API, on temporary folders only.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentcd_core::antigravity::parse_report;
use agentcd_core::{
    claude_code, codex, ClaudeCodeReader, CodexReader, Origin, ReadError, SourceId, WindowKind,
};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn fixture(name: &str) -> Vec<u8> {
    fs::read(Path::new(FIXTURES).join(name)).unwrap()
}

fn set_mtime(path: &Path, ago_s: u64) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(ago_s))
        .unwrap();
}

fn token_line(ts: &str, rate_limits: &str) -> String {
    format!(
        r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","info":{{}},"rate_limits":{rate_limits}}}}}"#
    )
}

const WEEKLY: &str = r#"{"limit_id":"codex","primary":{"used_percent":23.0,"window_minutes":10080,"resets_at":1794897479},"secondary":null,"credits":{},"plan_type":"promax"}"#;

fn rollout(home: &Path, rel: &str, lines: &[String], ago_s: u64) -> PathBuf {
    let path = home.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    set_mtime(&path, ago_s);
    path
}

#[test]
fn codex_missing_and_empty() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(
        codex::read(&tmp.path().join("none")),
        Err(ReadError::NotInstalled)
    );
    assert_eq!(codex::read(tmp.path()), Err(ReadError::NoData));
    fs::create_dir_all(tmp.path().join("sessions/2026/11/27")).unwrap();
    assert_eq!(codex::read(tmp.path()), Err(ReadError::NoData));
    assert_eq!(codex::fingerprint(tmp.path()), None);
}

#[test]
fn codex_real_line_from_this_machine() {
    let tmp = tempfile::tempdir().unwrap();
    let line = String::from_utf8(fixture("codex-token-count.jsonl")).unwrap();
    rollout(
        tmp.path(),
        "sessions/2026/11/27/rollout-a.jsonl",
        &[line.trim().to_owned()],
        5,
    );
    let s = codex::read(tmp.path()).unwrap();
    assert_eq!(
        (s.source, s.origin),
        (SourceId::Codex, Origin::CodexRollout)
    );
    assert_eq!(s.plan.as_deref(), Some("prolite"));
    assert_eq!(s.observed_ms, 1_795_789_054_506);
    assert_eq!(s.windows.len(), 1);
    let w = &s.windows[0];
    assert_eq!(
        (w.kind, w.minutes, w.used_percent, w.resets_at_ms),
        (
            WindowKind::SevenDay,
            Some(10_080),
            61.0,
            Some(1_796_108_434_000)
        )
    );
}

#[test]
fn codex_line_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let lines = vec![
        token_line("2026-11-10T19:00:00Z", WEEKLY),
        token_line(
            "2026-11-10T19:05:00Z",
            r#"{"primary":{"used_percent":12.5,"window_minutes":299,"resets_in_seconds":600},"secondary":{"used_percent":40,"window_minutes":0}}"#,
        ),
        token_line("2026-11-10T19:06:00Z", r#"{"limit_id":"premium","primary":{"used_percent":99,"window_minutes":300}}"#),
        token_line("2026-11-10T19:07:00Z", "null"),
        token_line("2026-11-10T19:08:00Z", r#"{"limit_id":"codex","primary":null,"secondary":null}"#),
        r#"{"timestamp":"2026-11-10T19:09:00Z","type":"response_item","payload":{"rate_limits":"token_count"}}"#.to_owned(),
        r#"{"timestamp":"2026-11-10T19:10:00Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_perc"#.to_owned(),
    ];
    rollout(tmp.path(), "sessions/2026/11/10/rollout-x.jsonl", &lines, 5);
    let s = codex::read(tmp.path()).unwrap();
    assert_eq!(s.observed_ms, 1_794_337_500_000, "the 19:05 line wins");
    assert_eq!(s.windows.len(), 1, "0-minute secondary skipped");
    let w = &s.windows[0];
    assert_eq!(
        (w.kind, w.minutes, w.used_percent),
        (WindowKind::FiveHour, Some(300), 12.5)
    );
    assert_eq!(
        w.resets_at_ms,
        Some(1_794_337_500_000 + 600_000),
        "resets_in_seconds from the line time"
    );
    assert_eq!(s.plan, None);
}

#[test]
fn codex_unusable_resets_at_falls_back_to_relative_time() {
    let line = token_line(
        "2026-11-10T19:05:00Z",
        r#"{"primary":{"used_percent":5,"window_minutes":300,"resets_at":0,"resets_in_seconds":60}}"#,
    );
    let s = codex::parse_line(&line).unwrap();
    assert_eq!(s.windows[0].resets_at_ms, Some(1_794_337_500_000 + 60_000));
}

#[test]
fn codex_newest_file_and_archived_sessions() {
    let tmp = tempfile::tempdir().unwrap();
    rollout(
        tmp.path(),
        "sessions/2026/11/09/rollout-old.jsonl",
        &[token_line("2026-11-09T10:00:00Z", WEEKLY)],
        3600,
    );
    let newer = WEEKLY.replace("23.0", "50.0");
    rollout(
        tmp.path(),
        "archived_sessions/rollout-new.jsonl",
        &[token_line("2026-11-10T10:00:00Z", &newer)],
        60,
    );
    let s = codex::read(tmp.path()).unwrap();
    assert_eq!(s.windows[0].used_percent, 50.0);
    assert_eq!(s.plan.as_deref(), Some("promax"));

    // A newer file without rate limits does not hide the older hit.
    rollout(
        tmp.path(),
        "sessions/2026/11/10/rollout-chat.jsonl",
        &[r#"{"type":"session_meta"}"#.to_owned()],
        1,
    );
    assert_eq!(
        codex::read(tmp.path()).unwrap().windows[0].used_percent,
        50.0
    );
    let fp = codex::fingerprint(tmp.path()).unwrap();
    assert!(fp.path.ends_with("rollout-chat.jsonl"));
}

#[test]
fn codex_only_reads_the_tail() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lines = vec![token_line("2026-11-10T10:00:00Z", WEEKLY)];
    let filler = format!(
        r#"{{"type":"response_item","payload":{{"text":"{}"}}}}"#,
        "x".repeat(1000)
    );
    lines.extend(std::iter::repeat_n(filler, 600));
    rollout(
        tmp.path(),
        "sessions/2026/11/10/rollout-big.jsonl",
        &lines,
        5,
    );
    assert_eq!(
        codex::read(tmp.path()),
        Err(ReadError::NoData),
        "the hit is more than 512 KiB from the end"
    );
    lines.push(token_line("2026-11-10T11:00:00Z", WEEKLY));
    rollout(
        tmp.path(),
        "sessions/2026/11/10/rollout-big.jsonl",
        &lines,
        5,
    );
    assert!(codex::read(tmp.path()).is_ok());
}

#[test]
fn codex_reader_skips_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let path = rollout(
        tmp.path(),
        "sessions/2026/11/10/rollout-a.jsonl",
        &[token_line("2026-11-10T10:00:00Z", WEEKLY)],
        30,
    );
    let mut reader = CodexReader::new(tmp.path());
    assert_eq!(reader.read(false).unwrap().windows[0].used_percent, 23.0);
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(
        &path,
        token_line("2026-11-10T10:00:00Z", &WEEKLY.replace("23.0", "24.0")) + "\n",
    )
    .unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    // Same length and modification time: the cached value stands until forced.
    assert_eq!(reader.read(false).unwrap().windows[0].used_percent, 23.0);
    assert_eq!(reader.read(true).unwrap().windows[0].used_percent, 24.0);
}

#[test]
fn agy_report_fixture_from_this_machine() {
    let s = parse_report(&fixture("agy-usage-report.json"), 1_795_786_000_000).unwrap();
    assert_eq!(
        (s.source, s.origin, s.observed_ms),
        (SourceId::Antigravity, Origin::AgyReport, 1_795_786_000_000)
    );
    let summary: Vec<_> = s
        .windows
        .iter()
        .map(|w| {
            (
                w.name.as_deref().unwrap(),
                w.kind,
                (w.used_percent * 10.0).round() / 10.0,
                w.resets_at_ms,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (
                "Gemini",
                WindowKind::FiveHour,
                91.7,
                Some(1_795_795_100_000)
            ),
            (
                "Gemini",
                WindowKind::SevenDay,
                83.1,
                Some(1_796_281_485_000)
            ),
            ("Claude/GPT", WindowKind::FiveHour, 0.0, None),
            (
                "Claude/GPT",
                WindowKind::SevenDay,
                50.0,
                Some(1_796_311_524_000)
            ),
        ]
    );
}

#[test]
fn agy_report_failures() {
    let report = String::from_utf8(fixture("agy-usage-report.json")).unwrap();
    let failed = report.replacen(r#""status":"SUCCESS""#, r#""status":"ERROR""#, 1);
    assert!(matches!(
        parse_report(failed.as_bytes(), 0),
        Err(ReadError::Format(_))
    ));
    let other = report.replacen(r#""name":"usage""#, r#""name":"help""#, 1);
    assert!(matches!(
        parse_report(other.as_bytes(), 0),
        Err(ReadError::Format(_))
    ));
    assert!(matches!(
        parse_report(b"Please sign in", 0),
        Err(ReadError::Format(_))
    ));
    let empty = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[]}}}"#;
    assert_eq!(parse_report(empty.as_bytes(), 0), Err(ReadError::NoData));
    let disabled = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[
        {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5,"disabled":true},
        {"id":"gemini-daily","window":"daily","remaining_fraction":0.5}]}]}}}"#;
    assert_eq!(parse_report(disabled.as_bytes(), 0), Err(ReadError::NoData));
}

fn claude_json(fetched: &str, util: &str) -> String {
    format!(
        r#"{{"oauthAccount":{{"accountUuid":"a","organizationType":"claude_pro"}},"cachedUsageUtilization":{{"fetchedAtMs":{fetched},"accountUuid":"a","utilization":{util}}}}}"#
    )
}

#[test]
fn claude_code_files() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join(".claude.json");
    assert_eq!(claude_code::read(&path), Err(ReadError::NotInstalled));
    fs::write(
        &path,
        claude_json(
            "1794635153747",
            r#"{"five_hour":{"utilization":42},"seven_day":null}"#,
        ),
    )
    .unwrap();
    let s = claude_code::read(&path).unwrap();
    assert_eq!(
        (s.origin, s.plan.as_deref(), s.windows.len()),
        (Origin::ClaudeCodeCache, Some("claude_pro"), 1)
    );
    assert_eq!(claude_code::plan_hint(&path).as_deref(), Some("claude_pro"));

    let mut reader = ClaudeCodeReader::new(&path);
    assert!(reader.read(false).is_ok());
    fs::write(&path, r#"{"cachedUsageUtilization": {"fetchedAt"#).unwrap();
    assert_eq!(
        reader.read(false).unwrap().windows[0].used_percent,
        42.0,
        "half-written file keeps the last value"
    );
    fs::write(
        &path,
        claude_json("1794635153747", r#"{"five_hour":{"utilization":43}}"#),
    )
    .unwrap();
    assert_eq!(reader.read(false).unwrap().windows[0].used_percent, 43.0);

    let big = tmp.path().join("big.json");
    File::create(&big)
        .unwrap()
        .set_len(claude_code::MAX_FILE + 1)
        .unwrap();
    assert!(matches!(claude_code::read(&big), Err(ReadError::Format(_))));
}

#[test]
#[ignore = "runs the real agy binary of this machine (about 10 s, no model turn)"]
fn real_agy_report() {
    let binary = agentcd_core::paths::find_agy().expect("agy installed");
    let own = agentcd_core::OwnPids::new();
    let s = agentcd_core::antigravity::run_usage_report(&binary, &own).unwrap();
    assert!(!s.windows.is_empty());
    assert!(s.windows.iter().all(|w| w.name.is_some()));
    assert!(own.snapshot().is_empty());
}

#[test]
fn model_helpers_and_contract_shape() {
    use agentcd_core::{sort_windows, QuotaWindow};
    let w = |kind, name: Option<&str>, minutes, used| QuotaWindow {
        kind,
        name: name.map(str::to_owned),
        minutes,
        used_percent: used,
        resets_at_ms: Some(1_000),
        reset_estimated: false,
    };
    let mut windows = vec![
        w(WindowKind::SevenDay, Some("Claude/GPT"), Some(10_080), 1.0),
        w(WindowKind::ModelWeek, Some("Fable"), Some(10_080), 2.0),
        w(WindowKind::SevenDay, None, Some(10_080), 3.0),
        w(WindowKind::FiveHour, Some("Claude/GPT"), Some(300), 4.0),
        w(WindowKind::FiveHour, None, Some(300), 5.0),
    ];
    sort_windows(&mut windows);
    let order: Vec<f64> = windows.iter().map(|w| w.used_percent).collect();
    assert_eq!(order, vec![5.0, 3.0, 4.0, 1.0, 2.0]);

    assert!(windows[0].has_reset(1_000));
    assert!(!windows[0].has_reset(999));
    assert_eq!(windows[0].remaining_percent(), 95.0);
    assert_eq!(WindowKind::for_minutes(299), WindowKind::FiveHour);
    assert_eq!(WindowKind::for_minutes(10_080), WindowKind::SevenDay);
    assert_eq!(WindowKind::for_minutes(1_440), WindowKind::Other);

    let json = serde_json::to_value(&windows[0]).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"kind": "fiveHour", "name": null, "minutes": 300, "usedPercent": 5.0, "resetsAtMs": 1000})
    );

    let codes: Vec<&str> = [
        ReadError::NotInstalled,
        ReadError::NoData,
        ReadError::Format("x".into()),
        ReadError::Io("PermissionDenied".into()),
        ReadError::Timeout,
        ReadError::Spawn("x".into()),
        ReadError::Unsupported,
    ]
    .iter()
    .map(ReadError::code)
    .collect();
    assert_eq!(
        codes,
        vec![
            "notInstalled",
            "noData",
            "format",
            "io",
            "timeout",
            "spawn",
            "unsupported"
        ]
    );
    assert!(!ReadError::NoData.is_failure() && ReadError::Timeout.is_failure());
    assert_eq!(ReadError::Unsupported.kind().key(), "app");
}
