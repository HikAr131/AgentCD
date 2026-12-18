//! Claude Desktop's local plan samples. A sample has no reset times or model breakdown; the
//! weekly usage of every sample is kept to check a projected weekly reset ([`super::cadence`]).

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::cadence::{OrgTag, UsagePoint, WeeklySeries};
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
    /// Only compared as an [`OrgTag`], never kept.
    org: Option<Value>,
    u: Option<Usage>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Usage {
    Limits { fh: Option<f64>, sd: Option<f64> },
    Invalid(serde::de::IgnoredAny),
}

impl Usage {
    fn weekly(&self) -> Option<f64> {
        match self {
            Usage::Limits { sd: Some(v), .. } if (0.0..=100.0).contains(v) => Some(*v),
            _ => None,
        }
    }
}

pub(super) fn read(path: &Path) -> ReadResult<(Snapshot, WeeklySeries)> {
    let bytes = read_capped(path, MAX_FILE)
        .map_err(|e| ReadError::from_io(&e, ReadError::NotInstalled))?
        .ok_or_else(|| ReadError::format("usage history too large"))?;
    parse(&bytes, now_ms())
}

fn parse(bytes: &[u8], now: i64) -> ReadResult<(Snapshot, WeeklySeries)> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let history: History =
        serde_json::from_slice(bytes).map_err(|_| ReadError::format("invalid usage history"))?;
    if history.version != 2 {
        return Err(ReadError::format("unknown usage history version"));
    }
    let samples: Vec<(i64, OrgField, Option<Usage>)> = history
        .samples
        .into_iter()
        .filter_map(|s| Some((s.t?, org_field(s.org.as_ref()), s.u)))
        .filter(|(t, _, _)| plausible_ms(*t) && *t <= now)
        .collect();
    let (observed_ms, org, usage) = samples
        .iter()
        .max_by_key(|(t, _, _)| *t)
        .ok_or(ReadError::NoData)?;
    let Some(Usage::Limits { fh, sd }) = usage else {
        return Err(ReadError::format("invalid usage sample"));
    };
    let mut windows = Vec::new();
    for (kind, value) in [(WindowKind::FiveHour, *fh), (WindowKind::SevenDay, *sd)] {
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
            reset_estimated: false,
        });
    }
    if windows.is_empty() {
        return Err(ReadError::NoData);
    }
    // A malformed organization does not count as "none": it joins no series.
    let mut sorted: Vec<UsagePoint> = samples
        .iter()
        .filter(|(_, o, _)| *org != OrgField::Malformed && o == org)
        .filter_map(|(t, _, u)| {
            Some(UsagePoint {
                at_ms: *t,
                used_percent: u.as_ref()?.weekly()?,
            })
        })
        .collect();
    sorted.sort_by_key(|p| p.at_ms);
    // Of samples written at the same time the last one counts, as for the snapshot.
    let mut points: Vec<UsagePoint> = Vec::with_capacity(sorted.len());
    for point in sorted {
        match points.last_mut() {
            Some(last) if last.at_ms == point.at_ms => *last = point,
            _ => points.push(point),
        }
    }
    let snapshot = Snapshot::new(
        SourceId::Claude,
        Origin::ClaudeDesktopCache,
        *observed_ms,
        None,
        windows,
    );
    let org = match org {
        OrgField::Known(tag) => Some(*tag),
        _ => None,
    };
    Ok((snapshot, WeeklySeries { org, points }))
}

/// A sample's organization: absent, a non-empty string, or anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OrgField {
    Absent,
    Known(OrgTag),
    Malformed,
}

fn org_field(value: Option<&Value>) -> OrgField {
    match value {
        None | Some(Value::Null) => OrgField::Absent,
        Some(v) => v
            .as_str()
            .and_then(OrgTag::of)
            .map_or(OrgField::Malformed, OrgField::Known),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 1_800_000_000_000;

    fn snapshot(bytes: &[u8]) -> ReadResult<Snapshot> {
        parse(bytes, NOW).map(|(s, _)| s)
    }

    #[test]
    fn newest_sample_only_ignores_future_timestamps_and_private_fields() {
        let history = json!({"version":2, "samples":[
            {"t": NOW-10, "org":"private", "u":{"fh":0, "sd":98.5}},
            {"t": NOW+10, "u":{"sd":100}},
            {"t": NOW-20, "u":{"fh":80}},
            {"t": NOW/1000, "u":{"fh":42}}
        ]});
        let s = snapshot(history.to_string().as_bytes()).unwrap();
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
        assert_eq!(snapshot(&bytes).unwrap().windows[0].used_percent, 5.0);
    }

    #[test]
    fn weekly_series_of_the_newest_organization() {
        let data = json!({"version":2, "samples":[
            {"t": NOW-40, "org":"Org-A", "u":{"sd":90}},
            {"t": NOW-30, "org":"org-b", "u":{"sd":5}},
            {"t": NOW-25, "org":"org-a", "u":{"fh":50}},
            {"t": NOW-20, "org":"org-a", "u":{"sd":101}},
            {"t": NOW-10, "org":"org-a", "u":{"sd":0}},
            {"t": NOW-10, "org":"org-a", "u":{"sd":0}},
            {"t": NOW-60, "org":"org-a", "u":{"sd":80}},
            {"t": NOW-5, "org":7, "u":{"sd":1}},
            {"t": NOW-1, "org":"org-a", "u":{"sd":1}}
        ]});
        let (s, series) = parse(data.to_string().as_bytes(), NOW).unwrap();
        assert_eq!(s.observed_ms, NOW - 1);
        assert_eq!(series.org, OrgTag::of("ORG-A"));
        let points: Vec<_> = series
            .points
            .iter()
            .map(|p| (p.at_ms, p.used_percent))
            .collect();
        assert_eq!(
            points,
            vec![
                (NOW - 60, 80.0),
                (NOW - 40, 90.0),
                (NOW - 10, 0.0),
                (NOW - 1, 1.0)
            ]
        );
        // Without an organization, samples without one go together; a malformed one joins nothing.
        let unknown = json!({"version":2, "samples":[
            {"t": NOW-20, "u":{"sd":40}},
            {"t": NOW-10, "org":7, "u":{"sd":90}},
            {"t": NOW-5, "org":"", "u":{"sd":90}},
            {"t": NOW, "org":null, "u":{"sd":3}}
        ]});
        let (_, series) = parse(unknown.to_string().as_bytes(), NOW).unwrap();
        assert_eq!(series.org, None);
        let points: Vec<_> = series.points.iter().map(|p| p.at_ms).collect();
        assert_eq!(points, vec![NOW - 20, NOW]);
        let malformed = json!({"version":2, "samples":[
            {"t": NOW-10, "org":7, "u":{"sd":90}},
            {"t": NOW, "org":7, "u":{"sd":3}}
        ]});
        let (s, series) = parse(malformed.to_string().as_bytes(), NOW).unwrap();
        assert_eq!(s.windows[0].used_percent, 3.0);
        assert_eq!(series, WeeklySeries::default());
    }

    #[test]
    fn samples_written_at_the_same_time_keep_the_last_like_the_snapshot() {
        let data = json!({"version":2, "samples":[
            {"t": NOW-60, "org":"o", "u":{"sd":98}},
            {"t": NOW, "org":"o", "u":{"sd":0}},
            {"t": NOW, "org":"o", "u":{"sd":98}}
        ]});
        let (s, series) = parse(data.to_string().as_bytes(), NOW).unwrap();
        assert_eq!(s.windows[0].used_percent, 98.0);
        assert_eq!(series.points.last().unwrap().used_percent, 98.0);
        assert_eq!(series.points.len(), 2);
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
            assert!(snapshot(history.to_string().as_bytes()).is_err());
        }
        assert!(snapshot(b"{").is_err());
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(MAX_FILE + 1).unwrap();
        assert!(matches!(read(file.path()), Err(ReadError::Format(_))));
    }
}
