//! Claude Desktop's local plan samples. A sample has no reset times or model breakdown.

use std::path::Path;

use serde::Deserialize;

use crate::error::{ReadError, ReadResult};
use crate::fsutil::read_capped;
use crate::model::{Origin, QuotaWindow, Snapshot, SourceId, WindowKind};
use crate::time::{now_ms, plausible_ms};

const MAX_FILE: u64 = 1 << 20;

#[derive(Deserialize)]
struct History {
    version: u8,
    samples: Vec<Sample>,
}

#[derive(Deserialize)]
struct Sample {
    t: Option<i64>,
    u: Option<Usage>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Usage {
    Limits { fh: Option<f64>, sd: Option<f64> },
    Invalid(serde::de::IgnoredAny),
}

pub(super) fn read(path: &Path) -> ReadResult<Snapshot> {
    let bytes = read_capped(path, MAX_FILE)
        .map_err(|e| ReadError::from_io(&e, ReadError::NotInstalled))?
        .ok_or_else(|| ReadError::format("usage history too large"))?;
    parse(&bytes, now_ms())
}

fn parse(bytes: &[u8], now: i64) -> ReadResult<Snapshot> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let history: History =
        serde_json::from_slice(bytes).map_err(|_| ReadError::format("invalid usage history"))?;
    if history.version != 2 {
        return Err(ReadError::format("unknown usage history version"));
    }
    let (observed_ms, usage) = history
        .samples
        .into_iter()
        .filter_map(|s| Some((s.t?, s.u)))
        .filter(|(t, _)| plausible_ms(*t) && *t <= now)
        .max_by_key(|(t, _)| *t)
        .ok_or(ReadError::NoData)?;
    let Some(Usage::Limits { fh, sd }) = usage else {
        return Err(ReadError::format("invalid usage sample"));
    };
    let mut windows = Vec::new();
    for (kind, value) in [(WindowKind::FiveHour, fh), (WindowKind::SevenDay, sd)] {
        let Some(used_percent) = value else { continue };
        if !(0.0..=100.0).contains(&used_percent) {
            return Err(ReadError::format("invalid usage percentage"));
        }
        windows.push(QuotaWindow {
            kind,
            name: None,
            minutes: Some(kind.canonical_minutes(0)),
            used_percent,
            resets_at_ms: None,
        });
    }
    if windows.is_empty() {
        return Err(ReadError::NoData);
    }
    Ok(Snapshot::new(
        SourceId::Claude,
        Origin::ClaudeDesktopCache,
        observed_ms,
        None,
        windows,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 1_800_000_000_000;

    #[test]
    fn newest_sample_only_ignores_future_timestamps_and_private_fields() {
        let history = json!({"version":2, "samples":[
            {"t": NOW-10, "org":"private", "u":{"fh":0, "sd":98.5}},
            {"t": NOW+10, "u":{"sd":100}},
            {"t": NOW-20, "u":{"fh":80}},
            {"t": NOW/1000, "u":{"fh":42}}
        ]});
        let s = parse(history.to_string().as_bytes(), NOW).unwrap();
        assert_eq!(s.observed_ms, NOW - 10);
        assert_eq!(s.windows.len(), 2);
        assert_eq!(s.windows[0].kind, WindowKind::FiveHour);
        assert_eq!(s.windows[0].used_percent, 0.0);
        assert_eq!(s.windows[1].kind, WindowKind::SevenDay);
        assert_eq!(s.windows[1].remaining_percent(), 1.5);
        assert!(s.windows.iter().all(|w| w.resets_at_ms.is_none()));
        assert!(!serde_json::to_string(&s).unwrap().contains("private"));
    }

    #[test]
    fn unusable_old_usage_does_not_invalidate_a_new_reading() {
        let data = json!({"version":2, "samples":[
            {"t": NOW-200, "u":null},
            {"t": NOW-100, "u":{"sd":"unknown"}},
            {"t": NOW, "u":{"sd":5}}
        ]});
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(data.to_string().as_bytes());
        assert_eq!(parse(&bytes, NOW).unwrap().windows[0].used_percent, 5.0);
    }

    #[test]
    fn unknown_shapes_and_out_of_range_values_are_not_quota() {
        for history in [
            json!({"version":3,"samples":[{"t":NOW,"u":{"sd":10}}]}),
            json!({"version":2,"samples":[{"t":NOW,"u":{"sd":"90"}}]}),
            json!({"version":2,"samples":[{"t":NOW,"u":{"sd":101}}]}),
            json!({"version":2,"samples":[{"t":NOW,"u":{"fh":-1}}]}),
            json!({"version":2,"samples":[{"t":NOW,"u":{"other":0}}]}),
            json!({"version":2,"samples":[{"t":NOW/1000,"u":{"fh":50}}]}),
        ] {
            assert!(parse(history.to_string().as_bytes(), NOW).is_err());
        }
        assert!(parse(b"{", NOW).is_err());
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(MAX_FILE + 1).unwrap();
        assert!(matches!(read(file.path()), Err(ReadError::Format(_))));
    }
}
