//! The cached `/usage` response: its raw headers, its content encoding and its JSON body.
//! Shared by both cache backends and by the Claude Code cache (same body shape).

use std::io::Read;

use serde_json::Value;

use crate::error::{ReadError, ReadResult};
use crate::fsutil::{find, i32_le};
use crate::model::{clamp_percent, QuotaWindow, WindowKind};
use crate::time::{parse_http_date_ms, parse_iso8601_ms};

/// The decoded body (and the stored body) is at most 1 MiB.
pub const MAX_BODY: usize = 1 << 20;
const MAX_ZSTD_WINDOW: u64 = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Identity,
    Gzip,
    Zstd,
    Brotli,
}

impl Encoding {
    /// `None` for a value no decoder exists for.
    pub fn parse(value: Option<&str>) -> Option<Encoding> {
        match value.map(|v| v.trim().to_ascii_lowercase()) {
            None => Some(Encoding::Identity),
            Some(v) => match v.as_str() {
                "" | "identity" => Some(Encoding::Identity),
                "gzip" | "x-gzip" => Some(Encoding::Gzip),
                "zstd" => Some(Encoding::Zstd),
                "br" => Some(Encoding::Brotli),
                _ => None,
            },
        }
    }
}

/// Decodes a stored body, refusing more than [`MAX_BODY`] bytes of output.
pub fn decode(raw: &[u8], encoding: Encoding) -> ReadResult<Vec<u8>> {
    if raw.len() > MAX_BODY {
        return Err(ReadError::format("body too large"));
    }
    let limit = MAX_BODY as u64 + 1;
    let mut out = Vec::new();
    let result = match encoding {
        Encoding::Identity => {
            out.extend_from_slice(raw);
            Ok(raw.len())
        }
        Encoding::Gzip => flate2::read::GzDecoder::new(raw)
            .take(limit)
            .read_to_end(&mut out),
        Encoding::Brotli => brotli_decompressor::Decompressor::new(raw, 4096)
            .take(limit)
            .read_to_end(&mut out),
        Encoding::Zstd => {
            match ruzstd::decoding::StreamingDecoder::new_with_max_window_size(raw, MAX_ZSTD_WINDOW)
            {
                Ok(decoder) => decoder.take(limit).read_to_end(&mut out),
                Err(_) => return Err(ReadError::format("zstd frame")),
            }
        }
    };
    match result {
        Ok(_) if out.len() <= MAX_BODY => Ok(out),
        Ok(_) => Err(ReadError::format("decoded body too large")),
        Err(_) => Err(ReadError::format("body does not decode")),
    }
}

/// What the response headers say about a cached entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseHead {
    pub status: u16,
    pub date_ms: Option<i64>,
    /// `None` when the header names an encoding without a decoder.
    pub encoding: Option<Encoding>,
}

/// Finds Chromium's raw header block (`HTTP/1.1 200\0name:value\0…\0\0`) inside a pickled
/// `HttpResponseInfo`. The block is a length-prefixed string; without a valid prefix it ends at
/// the first double NUL.
pub fn raw_header_block(stream0: &[u8]) -> Option<&[u8]> {
    let at = find(stream0, b"HTTP/")?;
    if at >= 4 {
        if let Some(len) = i32_le(stream0, at - 4) {
            if len > 0 && at + len as usize <= stream0.len() {
                return Some(&stream0[at..at + len as usize]);
            }
        }
    }
    let rest = &stream0[at..];
    let end = find(rest, b"\0\0").map(|e| e + 1).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Parses a NUL-separated raw header block.
pub fn parse_head(block: &[u8]) -> Option<ResponseHead> {
    let mut lines = block.split(|b| *b == 0);
    let status_line = std::str::from_utf8(lines.next()?).ok()?;
    let mut parts = status_line.split_ascii_whitespace();
    if !parts.next()?.starts_with("HTTP/") {
        return None;
    }
    let status: u16 = parts.next()?.parse().ok()?;
    let mut date_ms = None;
    let mut encoding = Some(Encoding::Identity);
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.eq_ignore_ascii_case("date") {
            date_ms = parse_http_date_ms(value);
        } else if name.eq_ignore_ascii_case("content-encoding") {
            encoding = Encoding::parse(Some(value));
        }
    }
    Some(ResponseHead {
        status,
        date_ms,
        encoding,
    })
}

/// Validates the head and decodes the body into JSON.
pub fn decode_response(stream0: &[u8], stream1: &[u8]) -> ReadResult<(ResponseHead, Value)> {
    let block =
        raw_header_block(stream0).ok_or_else(|| ReadError::format("no response headers"))?;
    let head = parse_head(block).ok_or_else(|| ReadError::format("bad status line"))?;
    if head.status != 200 {
        return Err(ReadError::format("status is not 200"));
    }
    let encoding = head
        .encoding
        .ok_or_else(|| ReadError::format("unknown content-encoding"))?;
    let decoded = decode(stream1, encoding)?;
    let json: Value =
        serde_json::from_slice(&decoded).map_err(|_| ReadError::format("body is not JSON"))?;
    if !json.is_object() {
        return Err(ReadError::format("body is not an object"));
    }
    Ok((head, json))
}

fn reset_ms(value: Option<&Value>) -> Option<i64> {
    parse_iso8601_ms(value?.as_str()?)
}

fn utilization_window(
    value: Option<&Value>,
    kind: WindowKind,
    name: Option<&str>,
) -> Option<QuotaWindow> {
    let obj = value?.as_object()?;
    let used = clamp_percent(obj.get("utilization")?.as_f64()?)?;
    Some(QuotaWindow {
        kind,
        name: name.map(str::to_owned),
        minutes: Some(kind.canonical_minutes(0)),
        used_percent: used,
        resets_at_ms: reset_ms(obj.get("resets_at")),
        reset_estimated: false,
    })
}

/// claude.ai's usage body → windows: `five_hour`, `seven_day`, every `weekly_scoped` limit with a
/// model name, then `seven_day_opus` / `seven_day_sonnet` for names not seen yet. A body with
/// none of `five_hour`, `seven_day`, `limits` is not a usage body.
pub fn usage_windows(body: &Value) -> ReadResult<Vec<QuotaWindow>> {
    let obj = body
        .as_object()
        .ok_or_else(|| ReadError::format("body is not an object"))?;
    if !["five_hour", "seven_day", "limits"]
        .iter()
        .any(|k| obj.contains_key(*k))
    {
        return Err(ReadError::format("not a usage body"));
    }
    let mut windows = Vec::new();
    windows.extend(utilization_window(
        obj.get("five_hour"),
        WindowKind::FiveHour,
        None,
    ));
    windows.extend(utilization_window(
        obj.get("seven_day"),
        WindowKind::SevenDay,
        None,
    ));
    let mut names: Vec<String> = Vec::new();
    if let Some(limits) = obj.get("limits").and_then(Value::as_array) {
        for limit in limits {
            if limit.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
                continue;
            }
            let Some(used) = limit
                .get("percent")
                .and_then(Value::as_f64)
                .and_then(clamp_percent)
            else {
                continue;
            };
            let name = limit
                .pointer("/scope/model/display_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !n.is_empty() && n.len() <= 64);
            let Some(name) = name else {
                continue;
            };
            if names.iter().any(|n| n == name) {
                continue;
            }
            names.push(name.to_owned());
            windows.push(QuotaWindow {
                kind: WindowKind::ModelWeek,
                name: Some(name.to_owned()),
                minutes: Some(10_080),
                used_percent: used,
                resets_at_ms: reset_ms(limit.get("resets_at")),
                reset_estimated: false,
            });
        }
    }
    for (key, name) in [("seven_day_opus", "Opus"), ("seven_day_sonnet", "Sonnet")] {
        if names.iter().any(|n| n == name) {
            continue;
        }
        if let Some(window) = utilization_window(obj.get(key), WindowKind::ModelWeek, Some(name)) {
            names.push(name.to_owned());
            windows.push(window);
        }
    }
    Ok(windows)
}

/// The organization usage URL inside a cache key: the text after the key's last space, else the
/// key without a leading `<digits>/<digits>/`. Must be
/// `https://claude.ai/api/organizations/<uuid>/usage`, optionally with a query.
pub fn is_usage_key(key: &str) -> bool {
    usage_key_org(key).is_some()
}

/// The organization uuid of a usage key ([`is_usage_key`]).
pub(crate) fn usage_key_org(key: &str) -> Option<&str> {
    let url = match key.rsplit_once(' ') {
        Some((_, url)) => url,
        None => strip_cache_prefix(key),
    };
    let rest = url.strip_prefix("https://claude.ai/api/organizations/")?;
    let (uuid, tail) = rest.split_once('/')?;
    let usage = tail == "usage"
        || tail
            .strip_prefix("usage")
            .is_some_and(|q| q.starts_with('?') && !q.contains(['#', ' ']));
    (is_uuid(uuid) && usage).then_some(uuid)
}

fn strip_cache_prefix(key: &str) -> &str {
    let mut rest = key;
    for _ in 0..2 {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || rest.as_bytes().get(digits) != Some(&b'/') {
            return key;
        }
        rest = &rest[digits + 1..];
    }
    rest
}

fn is_uuid(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ORG: &str = "0b9f3d2e-1a2b-4c3d-8e9f-0123456789ab";

    #[test]
    fn usage_keys() {
        assert!(is_usage_key(&format!(
            "1/0/https://claude.ai/api/organizations/{ORG}/usage"
        )));
        assert!(is_usage_key(&format!(
            "1/0/_dk_https://claude.ai https://claude.ai https://claude.ai/api/organizations/{ORG}/usage?skip_spend=1"
        )));
        assert!(is_usage_key(&format!(
            "https://claude.ai/api/organizations/{ORG}/usage?at_wall=1&skip_spend=1"
        )));
        assert!(!is_usage_key(&format!(
            "1/0/https://claude.ai/api/organizations/{ORG}/usage_v2"
        )));
        assert!(!is_usage_key(&format!(
            "1/0/https://claude.ai/api/organizations/{ORG}/usage/extra"
        )));
        assert!(!is_usage_key(
            "1/0/https://claude.ai/api/organizations/not-a-uuid/usage"
        ));
        assert!(!is_usage_key(&format!(
            "1/0/https://evil.example/api/organizations/{ORG}/usage"
        )));
        assert!(!is_usage_key(&format!(
            "1/0/http://claude.ai/api/organizations/{ORG}/usage"
        )));
        assert_eq!(
            usage_key_org(&format!(
                "1/0/https://claude.ai/api/organizations/{ORG}/usage?skip_spend=1"
            )),
            Some(ORG)
        );
        assert_eq!(
            usage_key_org(&format!(
                "1/0/https://claude.ai/api/organizations/{ORG}/usage_v2"
            )),
            None
        );
    }

    #[test]
    fn head_parsing() {
        let block = b"HTTP/1.1 200\0date:Fri, 27 Nov 2026 13:55:00 GMT\0content-encoding: zstd\0\0";
        let head = parse_head(block).unwrap();
        assert_eq!(head.status, 200);
        assert_eq!(head.date_ms, Some(1_795_787_700_000));
        assert_eq!(head.encoding, Some(Encoding::Zstd));
        let head = parse_head(b"HTTP/1.1 304\0\0").unwrap();
        assert_eq!(head.status, 304);
        let head = parse_head(b"HTTP/1.1 200\0Content-Encoding: compress\0\0").unwrap();
        assert_eq!(head.encoding, None);
        assert!(parse_head(b"garbage").is_none());
    }

    #[test]
    fn pickled_header_block() {
        let headers = b"HTTP/1.1 200\0date:Fri, 27 Nov 2026 13:55:00 GMT\0\0";
        let mut pickle = vec![0u8; 36];
        pickle.extend_from_slice(&(headers.len() as i32).to_le_bytes());
        pickle.extend_from_slice(headers);
        pickle.extend_from_slice(b"\x05\0\0\0trailing HTTP/ noise");
        assert_eq!(raw_header_block(&pickle), Some(&headers[..]));
        assert!(raw_header_block(b"nothing here").is_none());
    }

    #[test]
    fn body_rules() {
        let body = json!({
            "five_hour": null,
            "seven_day": {"utilization": 17.0, "resets_at": "2026-12-03T21:00:00.123456+00:00"},
            "seven_day_opus": {"utilization": 103.0, "resets_at": null},
            "seven_day_sonnet": null,
            "limits": [
                {"kind": "weekly_all", "percent": 17, "resets_at": "2026-12-03T21:00:00+00:00", "scope": null},
                {"kind": "weekly_scoped", "percent": 0, "resets_at": "2026-12-03T21:00:00.000001+00:00",
                 "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}},
                {"kind": "weekly_scoped", "percent": 40, "scope": {"model": {"display_name": "Opus"}}},
                {"kind": "weekly_scoped", "percent": 5, "scope": {"model": {"display_name": ""}}},
                {"kind": "weekly_scoped", "percent": "x", "scope": {"model": {"display_name": "Bad"}}}
            ]
        });
        let windows = usage_windows(&body).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].kind, WindowKind::SevenDay);
        assert_eq!(windows[0].used_percent, 17.0);
        assert_eq!(windows[0].resets_at_ms, Some(1_796_331_600_123));
        assert_eq!(windows[1].name.as_deref(), Some("Fable"));
        assert_eq!(windows[1].kind, WindowKind::ModelWeek);
        assert_eq!(windows[2].name.as_deref(), Some("Opus"));
        assert_eq!(
            windows[2].used_percent, 40.0,
            "scoped limit wins over seven_day_opus"
        );
        assert!(windows.iter().all(|w| w.kind != WindowKind::FiveHour));
    }

    #[test]
    fn invalid_utilization_is_not_recorded_as_zero_or_full() {
        let body =
            json!({"five_hour": {"utilization": -3}, "seven_day_opus": {"utilization": 103}});
        assert!(usage_windows(&body).unwrap().is_empty());
        let valid =
            json!({"five_hour": {"utilization": 0}, "seven_day_opus": {"utilization": 100}});
        let windows = usage_windows(&valid).unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].used_percent, 0.0);
        assert_eq!(windows[0].minutes, Some(300));
        assert_eq!(windows[1].name.as_deref(), Some("Opus"));
        assert_eq!(windows[1].used_percent, 100.0);
    }

    #[test]
    fn not_a_usage_body() {
        assert!(usage_windows(&json!({"type": "error"})).is_err());
        assert!(usage_windows(&json!([1, 2])).is_err());
        assert_eq!(
            usage_windows(&json!({"five_hour": null, "seven_day": null})).unwrap(),
            vec![]
        );
    }

    #[test]
    fn encodings() {
        let text = br#"{"five_hour":null}"#;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, text).unwrap();
        let gz = gz.finish().unwrap();
        assert_eq!(decode(&gz, Encoding::Gzip).unwrap(), text);
        let zst = ruzstd::encoding::compress_to_vec(
            &text[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        assert_eq!(decode(&zst, Encoding::Zstd).unwrap(), text);
        let mut br = Vec::new();
        {
            let mut w = brotli::CompressorWriter::new(&mut br, 4096, 5, 22);
            std::io::Write::write_all(&mut w, text).unwrap();
        }
        assert_eq!(decode(&br, Encoding::Brotli).unwrap(), text);
        assert!(decode(b"not gzip", Encoding::Gzip).is_err());
        assert!(decode(b"not zstd", Encoding::Zstd).is_err());
        assert_eq!(Encoding::parse(Some("compress")), None);
        assert_eq!(Encoding::parse(None), Some(Encoding::Identity));
    }

    #[test]
    fn decoded_size_cap() {
        let big = vec![b' '; MAX_BODY + 10];
        let zst = ruzstd::encoding::compress_to_vec(
            &big[..],
            ruzstd::encoding::CompressionLevel::Fastest,
        );
        assert!(zst.len() < MAX_BODY);
        assert!(decode(&zst, Encoding::Zstd).is_err());
        assert!(decode(&big, Encoding::Identity).is_err());
    }
}
