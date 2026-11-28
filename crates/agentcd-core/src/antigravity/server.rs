//! The running Antigravity language server, found through its daemon files and asked for the
//! quota summary on 127.0.0.1, then for the user status, of which only the plan name
//! (`userStatus.userTier.name`, "Google AI Pro") is kept: the name, e-mail and picture in the
//! same answer are skipped unread. The CSRF token is read from the daemon file right before the
//! requests and dropped after them; it is never stored, logged or sent anywhere else.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

use super::http;
use super::summary::{summary_windows, user_status_windows};
use crate::error::{ReadError, ReadResult};
use crate::fsutil::{modified_ms, read_capped};
use crate::model::{Origin, QuotaWindow, Snapshot, SourceId};
use crate::time::now_ms;

pub const SUMMARY_PATH: &str =
    "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary";
pub const STATUS_PATH: &str = "/exa.language_server_pb.LanguageServerService/GetUserStatus";
const SUMMARY_BODY: &[u8] = br#"{"forceRefresh":true}"#;
const STATUS_BODY: &[u8] =
    br#"{"metadata":{"ideName":"antigravity","extensionName":"antigravity","ideVersion":"unknown","locale":"en"}}"#;
pub const TIMEOUT: Duration = Duration::from_secs(2);
pub const MAX_RESPONSE: usize = 256 * 1024;
const MAX_DAEMON_FILE: u64 = 64 * 1024;
const MAX_DAEMON_FILES: usize = 32;

/// The daemon folders: `~/.gemini/antigravity/daemon` and `~/.gemini/antigravity-ide/daemon`.
pub fn daemon_dirs(gemini_home: &Path) -> [PathBuf; 2] {
    [
        gemini_home.join("antigravity").join("daemon"),
        gemini_home.join("antigravity-ide").join("daemon"),
    ]
}

/// `hub_*.json` and `ls_*.json` daemon files, newest first.
pub fn daemon_files(gemini_home: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(i64, PathBuf)> = Vec::new();
    for dir in daemon_dirs(gemini_home) {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if !(name.starts_with("hub_") || name.starts_with("ls_")) || !name.ends_with(".json") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                found.push((modified_ms(&meta), entry.path()));
            }
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p)| p).collect()
}

struct Daemon {
    pid: u32,
    port: u16,
    token: String,
}

fn read_daemon(path: &Path) -> Option<Daemon> {
    let bytes = read_capped(path, MAX_DAEMON_FILE).ok()??;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let pid = u32::try_from(v.get("pid")?.as_u64()?)
        .ok()
        .filter(|p| *p != 0)?;
    let port = u16::try_from(v.get("httpPort")?.as_u64()?)
        .ok()
        .filter(|p| *p != 0)?;
    let token = v.get("csrfToken")?.as_str()?;
    if token.is_empty() || token.len() > 512 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    Some(Daemon {
        pid,
        port,
        token: token.to_owned(),
    })
}

fn root(body: &[u8]) -> ReadResult<Value> {
    let mut v: Value =
        serde_json::from_slice(body).map_err(|_| ReadError::format("server answer is not JSON"))?;
    if v.get("response").is_some_and(Value::is_object) {
        v = v["response"].take();
    }
    if !v.is_object() {
        return Err(ReadError::format("server answer is not an object"));
    }
    Ok(v)
}

fn snapshot(observed_ms: i64, plan: Option<String>, windows: Vec<QuotaWindow>) -> Snapshot {
    Snapshot::new(
        SourceId::Antigravity,
        Origin::AgyServer,
        observed_ms,
        plan,
        windows,
    )
}

/// The plan's display name in a user-status answer (`userStatus.userTier.name`, also under
/// `response`). Every other field is skipped unread.
pub(crate) fn user_tier(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct Tier {
        name: Option<String>,
    }
    #[derive(Deserialize)]
    struct Status {
        #[serde(rename = "userTier")]
        user_tier: Option<Tier>,
    }
    #[derive(Deserialize)]
    struct Root {
        #[serde(rename = "userStatus")]
        user_status: Option<Status>,
        response: Option<Box<Root>>,
    }
    let root: Root = serde_json::from_slice(body).ok()?;
    let status = root
        .user_status
        .or_else(|| root.response.and_then(|inner| inner.user_status))?;
    crate::plan::antigravity_plan_name(&status.user_tier?.name?)
}

/// The quota part of a user-status answer (`userStatus.cascadeModelConfigData`, also under
/// `response`), rebuilt as `{"userStatus": {"cascadeModelConfigData": …}}` for
/// [`user_status_windows`]. The name, e-mail and picture beside it are skipped unread.
fn status_quota(body: &[u8]) -> ReadResult<Value> {
    #[derive(Deserialize)]
    struct Status {
        #[serde(rename = "cascadeModelConfigData")]
        quota: Option<Value>,
    }
    #[derive(Deserialize)]
    struct Root {
        #[serde(rename = "userStatus")]
        user_status: Option<Status>,
        response: Option<Box<Root>>,
    }
    let root: Root =
        serde_json::from_slice(body).map_err(|_| ReadError::format("server answer is not JSON"))?;
    let quota = root
        .user_status
        .or_else(|| root.response.and_then(|inner| inner.user_status))
        .and_then(|status| status.quota)
        .unwrap_or(Value::Null);
    Ok(serde_json::json!({ "userStatus": { "cascadeModelConfigData": quota } }))
}

/// Asks one server. An answer without windows is still an answer.
pub(crate) fn query(port: u16, token: &str, timeout: Duration) -> ReadResult<Snapshot> {
    let headers = [
        ("Connect-Protocol-Version", "1"),
        ("Content-Type", "application/json"),
        ("X-Codeium-Csrf-Token", token),
    ];
    let response = http::post(
        port,
        SUMMARY_PATH,
        &headers,
        SUMMARY_BODY,
        timeout,
        MAX_RESPONSE,
    )?;
    let observed = |date: Option<i64>| date.unwrap_or_else(now_ms);
    let status = || {
        http::post(
            port,
            STATUS_PATH,
            &headers,
            STATUS_BODY,
            timeout,
            MAX_RESPONSE,
        )
    };
    match response.status {
        200 => {
            let windows = summary_windows(&root(&response.body)?);
            // The plan is a bonus: a status request that fails leaves it unknown.
            let plan = status()
                .ok()
                .filter(|answer| answer.status == 200)
                .and_then(|answer| user_tier(&answer.body));
            Ok(snapshot(observed(response.date_ms), plan, windows))
        }
        404 => {
            let status = status()?;
            if status.status != 200 {
                return Err(ReadError::format("server status request failed"));
            }
            Ok(snapshot(
                observed(status.date_ms),
                user_tier(&status.body),
                user_status_windows(&status_quota(&status.body)?),
            ))
        }
        401 | 403 => Err(ReadError::format("server refused the request")),
        300..=399 => Err(ReadError::format("server redirected")),
        _ => Err(ReadError::format("server request failed")),
    }
}

/// Asks every live server named by a daemon file (newest first) until one answers.
/// `Ok(None)` when no server runs; an error when servers run but none answered.
pub fn read_server(gemini_home: &Path) -> ReadResult<Option<Snapshot>> {
    read_server_with(gemini_home, crate::process::is_antigravity_process, TIMEOUT)
}

pub(crate) fn read_server_with(
    gemini_home: &Path,
    is_server: impl Fn(u32) -> bool,
    timeout: Duration,
) -> ReadResult<Option<Snapshot>> {
    let mut tried: Vec<(u32, u16)> = Vec::new();
    let mut last_error = None;
    for path in daemon_files(gemini_home).into_iter().take(MAX_DAEMON_FILES) {
        let Some(daemon) = read_daemon(&path) else {
            continue;
        };
        if tried.contains(&(daemon.pid, daemon.port)) || !is_server(daemon.pid) {
            continue;
        }
        tried.push((daemon.pid, daemon.port));
        match query(daemon.port, &daemon.token, timeout) {
            Ok(snapshot) => return Ok(Some(snapshot)),
            Err(error) => last_error = Some(error),
        }
    }
    match last_error {
        Some(error) => Err(error),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::WindowKind;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    /// Serves canned answers; reports each request's path and token header.
    fn fake_server(
        answers: Vec<(&'static str, String)>,
    ) -> (u16, mpsc::Receiver<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for (status, body) in answers {
                let Ok((mut conn, _)) = listener.accept() else {
                    return;
                };
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                while find(&raw, b"\r\n\r\n").is_none() {
                    let n = conn.read(&mut buf).unwrap();
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                let text = String::from_utf8_lossy(&raw).to_string();
                let path = text.split(' ').nth(1).unwrap_or_default().to_owned();
                let token = text
                    .lines()
                    .find_map(|l| l.strip_prefix("X-Codeium-Csrf-Token: "))
                    .unwrap_or_default()
                    .to_owned();
                let _ = tx.send((path, token));
                if status == "hang" {
                    thread::sleep(Duration::from_secs(5));
                    continue;
                }
                let reply = if status == "chunked" {
                    format!(
                        "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: application/json\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
                        body.len(),
                        body
                    )
                } else {
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nDate: Fri, 27 Nov 2026 13:55:00 GMT\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    )
                };
                let _ = conn.write_all(reply.as_bytes());
            }
        });
        (port, rx)
    }

    use crate::fsutil::find;

    const SUMMARY: &str = r#"{"response": {"groups": [
        {"displayName": "Gemini Models", "buckets": [
            {"bucketId": "gemini-weekly", "displayName": "Weekly", "window": "weekly", "remainingFraction": 0.25,
             "resetTime": "2026-12-03T07:04:45Z"},
            {"bucketId": "gemini-5h", "window": "5h", "remainingFraction": 0.5, "disabled": true}]},
        {"displayName": "Claude and GPT models", "buckets": [
            {"bucketId": "3p-5h", "window": "5h", "remainingFraction": 1, "resetTime": "1970-01-01T00:00:00Z"}]}]}}"#;

    const STATUS_WITH_TIER: &str = r#"{"userStatus": {"name": "Someone", "email": "x@example.com",
        "planStatus": {"planInfo": {"planName": "Pro"}},
        "userTier": {"id": "g1-pro-tier", "name": "Google AI Pro", "description": "Google AI Pro"}}}"#;

    #[test]
    fn summary_success() {
        let (port, rx) = fake_server(vec![
            ("200 OK", SUMMARY.to_owned()),
            ("200 OK", STATUS_WITH_TIER.to_owned()),
        ]);
        let s = query(port, "tok-123", TIMEOUT).unwrap();
        let (path, token) = rx.recv().unwrap();
        assert_eq!(path, SUMMARY_PATH);
        assert_eq!(token, "tok-123");
        assert_eq!(
            rx.recv().unwrap(),
            (STATUS_PATH.to_owned(), "tok-123".to_owned())
        );
        assert_eq!(s.plan.as_deref(), Some("Google AI Pro"));
        assert_eq!(s.origin, Origin::AgyServer);
        assert_eq!(s.observed_ms, 1_795_787_700_000);
        assert_eq!(s.windows.len(), 2, "disabled bucket skipped");
        let gemini = s
            .windows
            .iter()
            .find(|w| w.name.as_deref() == Some("Gemini"))
            .unwrap();
        assert_eq!(
            (gemini.kind, gemini.used_percent),
            (WindowKind::SevenDay, 75.0)
        );
        let third = s
            .windows
            .iter()
            .find(|w| w.name.as_deref() == Some("Claude/GPT"))
            .unwrap();
        assert_eq!(
            (third.kind, third.used_percent, third.resets_at_ms),
            (WindowKind::FiveHour, 0.0, None)
        );
    }

    #[test]
    fn chunked_answer() {
        let (port, _rx) = fake_server(vec![
            ("chunked", SUMMARY.to_owned()),
            ("404 Not Found", "{}".to_owned()),
        ]);
        let s = query(port, "t", TIMEOUT).unwrap();
        assert_eq!(s.windows.len(), 2);
        assert_eq!(
            s.plan, None,
            "a failed status request leaves the plan unknown"
        );
    }

    #[test]
    fn only_a_sane_tier_name_is_kept() {
        assert_eq!(
            user_tier(
                br#"{"response": {"userStatus": {"userTier": {"name": " Google AI Ultra "}}}}"#
            )
            .as_deref(),
            Some("Google AI Ultra")
        );
        assert_eq!(
            user_tier(br#"{"userStatus": {"userTier": {"name": ""}}}"#),
            None
        );
        assert_eq!(
            user_tier(br#"{"userStatus": {"userTier": {"name": "a\nb"}}}"#),
            None
        );
        let long = format!(
            r#"{{"userStatus": {{"userTier": {{"name": "{}"}}}}}}"#,
            "x".repeat(41)
        );
        assert_eq!(user_tier(long.as_bytes()), None);
        assert_eq!(
            user_tier(br#"{"userStatus": {"email": "x@example.com"}}"#),
            None
        );
        assert_eq!(user_tier(b"not json"), None);
    }

    #[test]
    fn not_found_falls_back_to_user_status() {
        let status = r#"{"userStatus": {"name": "Someone", "email": "x@example.com", "userTier": {"name": "Google AI Pro"}, "cascadeModelConfigData": {"clientModelConfigs": [
            {"label": "Gemini 4 Neon", "quotaInfo": {"remainingFraction": 0.4, "resetTime": "2026-12-03T07:04:45Z"}}]}}}"#;
        let (port, rx) = fake_server(vec![
            ("404 Not Found", "{}".to_owned()),
            ("200 OK", status.to_owned()),
        ]);
        let s = query(port, "t", TIMEOUT).unwrap();
        assert_eq!(rx.recv().unwrap().0, SUMMARY_PATH);
        assert_eq!(rx.recv().unwrap().0, STATUS_PATH);
        assert_eq!(s.windows.len(), 1);
        assert_eq!(s.windows[0].name.as_deref(), Some("Gemini 4 Neon"));
        assert_eq!(s.windows[0].kind, WindowKind::FiveHour);
        assert_eq!(s.plan.as_deref(), Some("Google AI Pro"));
    }

    #[test]
    fn timeout_redirect_refusal_and_oversize() {
        let (port, _rx) = fake_server(vec![("hang", String::new())]);
        let started = std::time::Instant::now();
        assert_eq!(
            query(port, "t", Duration::from_millis(400)).err(),
            Some(ReadError::Timeout)
        );
        assert!(started.elapsed() < Duration::from_secs(3));

        let (port, _rx) = fake_server(vec![("302 Found", String::new())]);
        assert!(matches!(
            query(port, "t", TIMEOUT),
            Err(ReadError::Format(_))
        ));
        let (port, _rx) = fake_server(vec![("401 Unauthorized", "missing CSRF token".to_owned())]);
        assert!(matches!(
            query(port, "t", TIMEOUT),
            Err(ReadError::Format(_))
        ));
        let (port, _rx) = fake_server(vec![("200 OK", "x".repeat(MAX_RESPONSE + 1))]);
        assert!(matches!(
            query(port, "t", TIMEOUT),
            Err(ReadError::Format(_))
        ));
        let (port, _rx) = fake_server(vec![("200 OK", "not json".to_owned())]);
        assert!(matches!(
            query(port, "t", TIMEOUT),
            Err(ReadError::Format(_))
        ));
    }

    #[test]
    fn closed_port_is_an_error() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        assert!(query(port, "t", Duration::from_millis(500)).is_err());
        assert!(query(port, "bad\r\nInjected: 1", TIMEOUT).is_err());
    }

    #[test]
    fn daemon_discovery() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            read_server_with(home.path(), |_| true, TIMEOUT),
            Ok(None),
            "no daemon folder"
        );
        let (port, _rx) = fake_server(vec![
            ("200 OK", SUMMARY.to_owned()),
            ("200 OK", STATUS_WITH_TIER.to_owned()),
        ]);
        let dir = home.path().join("antigravity").join("daemon");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("hub_1.json"),
            format!(r#"{{"pid": 4242, "httpPort": {port}, "httpsPort": 1, "csrfToken": "abc"}}"#),
        )
        .unwrap();
        fs::write(dir.join("ls_2.json"), "{broken").unwrap();
        fs::write(dir.join("other.json"), r#"{"pid": 1}"#).unwrap();
        assert_eq!(
            read_server_with(home.path(), |_| false, TIMEOUT),
            Ok(None),
            "dead pid"
        );
        let s = read_server_with(home.path(), |pid| pid == 4242, TIMEOUT)
            .unwrap()
            .unwrap();
        assert_eq!(s.windows.len(), 2);
    }
}
