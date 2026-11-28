//! Antigravity's quota summary (`groups[].buckets[]`) → windows. The loopback server answers in
//! camel case; agy's `/usage` report uses snake case. Where both spellings appear, camel case wins.

use serde_json::{Map, Value};

use crate::model::{clamp_percent, QuotaWindow, WindowKind};
use crate::time::{parse_iso8601_ms, plausible_ms};

fn field<'a>(obj: &'a Map<String, Value>, camel: &str, snake: &str) -> Option<&'a Value> {
    obj.get(camel)
        .filter(|v| !v.is_null())
        .or_else(|| obj.get(snake).filter(|v| !v.is_null()))
}

/// Display name of a model group: `Gemini Argon`, `Gemini`, `Claude/GPT`, else the vendor's own.
pub fn group_name(display: &str) -> Option<String> {
    let display = display.trim();
    if display.is_empty() {
        return None;
    }
    let lower = display.to_lowercase();
    let name = if lower.contains("gemini") && lower.contains("argon") {
        "Gemini Argon"
    } else if lower.contains("gemini") {
        "Gemini"
    } else if lower.contains("claude") || lower.contains("gpt") || lower.contains("third") {
        "Claude/GPT"
    } else {
        return Some(display.chars().take(48).collect());
    };
    Some(name.to_owned())
}

fn kind_of(text: &str) -> Option<WindowKind> {
    let t = text.to_lowercase().replace('_', "-");
    if t.contains("week") || t.contains("7d") {
        Some(WindowKind::SevenDay)
    } else if ["5h", "5-hour", "five-hour", "five hour", "session"]
        .iter()
        .any(|k| t.contains(k))
    {
        Some(WindowKind::FiveHour)
    } else {
        None
    }
}

/// The bucket's kind from its `window`, then its id, then its name; `None` skips the bucket.
pub fn bucket_kind(
    window: Option<&str>,
    id: Option<&str>,
    name: Option<&str>,
) -> Option<WindowKind> {
    [window, id, name].into_iter().flatten().find_map(kind_of)
}

fn remaining_fraction(bucket: &Map<String, Value>) -> Option<f64> {
    if let Some(x) =
        field(bucket, "remainingFraction", "remaining_fraction").and_then(Value::as_f64)
    {
        return Some(x);
    }
    for value in bucket.values() {
        if let Some(obj) = value.as_object() {
            if obj.get("case").and_then(Value::as_str) == Some("remainingFraction") {
                if let Some(x) = obj.get("value").and_then(Value::as_f64) {
                    return Some(x);
                }
            }
        }
    }
    let remaining = bucket.get("remaining")?.as_object()?;
    field(remaining, "remainingFraction", "remaining_fraction")?.as_f64()
}

fn epoch_ms(x: f64) -> Option<i64> {
    if !x.is_finite() || x > 1e15 || x < -1e15 {
        return None;
    }
    Some(if x.abs() > 1e11 {
        x.round() as i64
    } else {
        (x * 1000.0).round() as i64
    })
}

/// A reset time (ISO 8601, epoch seconds or milliseconds, or `{seconds}`). The epoch itself
/// (`1970-01-01T00:00:00Z`, `0`) means the window has not started: `None`.
pub fn parse_reset(value: Option<&Value>) -> Option<i64> {
    let ms = match value? {
        Value::String(s) => {
            let s = s.trim();
            match s.parse::<f64>() {
                Ok(x) => epoch_ms(x)?,
                Err(_) => parse_iso8601_ms(s)?,
            }
        }
        Value::Number(n) => epoch_ms(n.as_f64()?)?,
        Value::Object(o) => {
            let secs = o.get("seconds")?;
            let secs = secs
                .as_f64()
                .or_else(|| secs.as_str()?.trim().parse().ok())?;
            epoch_ms(secs.trunc())?
        }
        _ => return None,
    };
    (ms > 0 && plausible_ms(ms)).then_some(ms)
}

fn window(
    name: &str,
    kind: WindowKind,
    remaining: f64,
    resets_at_ms: Option<i64>,
) -> Option<QuotaWindow> {
    if !remaining.is_finite() {
        return None;
    }
    let used = clamp_percent((1.0 - remaining.clamp(0.0, 1.0)) * 100.0)?;
    Some(QuotaWindow {
        kind,
        name: Some(name.to_owned()),
        minutes: Some(kind.canonical_minutes(0)),
        used_percent: used,
        resets_at_ms,
    })
}

/// Every enabled bucket of every named group; a bucket without a kind or a remaining fraction is
/// skipped, as is a second bucket of the same group and kind.
pub fn summary_windows(summary: &Value) -> Vec<QuotaWindow> {
    let mut out: Vec<QuotaWindow> = Vec::new();
    let Some(groups) = summary.get("groups").and_then(Value::as_array) else {
        return out;
    };
    for group in groups {
        let Some(group) = group.as_object() else {
            continue;
        };
        let Some(name) = field(group, "displayName", "name")
            .and_then(Value::as_str)
            .and_then(group_name)
        else {
            continue;
        };
        let Some(buckets) = group.get("buckets").and_then(Value::as_array) else {
            continue;
        };
        for bucket in buckets {
            let Some(bucket) = bucket.as_object() else {
                continue;
            };
            if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let text =
                |camel: &str, snake: &str| field(bucket, camel, snake).and_then(Value::as_str);
            let Some(kind) = bucket_kind(
                bucket.get("window").and_then(Value::as_str),
                text("bucketId", "id"),
                text("displayName", "name"),
            ) else {
                continue;
            };
            let Some(remaining) = remaining_fraction(bucket) else {
                continue;
            };
            if out
                .iter()
                .any(|w| w.kind == kind && w.name.as_deref() == Some(name.as_str()))
            {
                continue;
            }
            let reset = parse_reset(field(bucket, "resetTime", "reset_time"));
            out.extend(window(&name, kind, remaining, reset));
        }
    }
    out
}

/// `GetUserStatus` (the IDE's server): `userStatus.cascadeModelConfigData.clientModelConfigs[]`
/// with `label` and `quotaInfo {remainingFraction, resetTime}` → 5-hour windows named by label.
pub fn user_status_windows(root: &Value) -> Vec<QuotaWindow> {
    let mut out: Vec<QuotaWindow> = Vec::new();
    let Some(configs) = root
        .pointer("/userStatus/cascadeModelConfigData/clientModelConfigs")
        .and_then(Value::as_array)
    else {
        return out;
    };
    for config in configs {
        let Some(label) = config
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|l| !l.is_empty())
        else {
            continue;
        };
        let label: String = label.chars().take(48).collect();
        let Some(quota) = config.get("quotaInfo").and_then(Value::as_object) else {
            continue;
        };
        let Some(remaining) =
            field(quota, "remainingFraction", "remaining_fraction").and_then(Value::as_f64)
        else {
            continue;
        };
        if out
            .iter()
            .any(|w| w.name.as_deref() == Some(label.as_str()))
        {
            continue;
        }
        let reset = parse_reset(field(quota, "resetTime", "reset_time"));
        out.extend(window(&label, WindowKind::FiveHour, remaining, reset));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn group_names() {
        assert_eq!(group_name("Gemini Models").as_deref(), Some("Gemini"));
        assert_eq!(
            group_name("Gemini 4 Argon").as_deref(),
            Some("Gemini Argon")
        );
        assert_eq!(
            group_name("Claude and GPT models").as_deref(),
            Some("Claude/GPT")
        );
        assert_eq!(
            group_name("Third-party models").as_deref(),
            Some("Claude/GPT")
        );
        assert_eq!(group_name("Other").as_deref(), Some("Other"));
        assert_eq!(group_name("  ").as_deref(), None);
    }

    #[test]
    fn bucket_kinds() {
        assert_eq!(
            bucket_kind(Some("weekly"), None, None),
            Some(WindowKind::SevenDay)
        );
        assert_eq!(
            bucket_kind(Some("5h"), Some("gemini-weekly"), None),
            Some(WindowKind::FiveHour)
        );
        assert_eq!(
            bucket_kind(None, Some("3p_5h"), None),
            Some(WindowKind::FiveHour)
        );
        assert_eq!(
            bucket_kind(None, None, Some("Five Hour Limit")),
            Some(WindowKind::FiveHour)
        );
        assert_eq!(bucket_kind(Some("daily"), Some("x"), Some("y")), None);
        assert_eq!(
            bucket_kind(Some("7d"), None, None),
            Some(WindowKind::SevenDay)
        );
    }

    #[test]
    fn resets() {
        assert_eq!(parse_reset(Some(&json!("1970-01-01T00:00:00Z"))), None);
        assert_eq!(parse_reset(Some(&json!(0))), None);
        assert_eq!(parse_reset(Some(&json!("0"))), None);
        assert_eq!(
            parse_reset(Some(&json!("2026-12-03T07:04:45Z"))),
            Some(1_796_281_485_000)
        );
        assert_eq!(
            parse_reset(Some(&json!(1_796_281_485))),
            Some(1_796_281_485_000)
        );
        assert_eq!(
            parse_reset(Some(&json!(1_796_281_485_000i64))),
            Some(1_796_281_485_000)
        );
        assert_eq!(
            parse_reset(Some(&json!({"seconds": "1796281485", "nanos": 5}))),
            Some(1_796_281_485_000)
        );
        assert_eq!(parse_reset(Some(&json!(true))), None);
        assert_eq!(parse_reset(None), None);
    }

    #[test]
    fn camel_case_wins_and_variants() {
        let summary = json!({"groups": [{"displayName": "Gemini", "name": "Claude", "buckets": [
            {"bucketId": "g-week", "id": "g-5h", "remainingFraction": 0.25, "remaining_fraction": 0.9,
             "resetTime": "2026-12-03T07:04:45Z"},
            {"bucketId": "g-5h", "quota": {"case": "remainingFraction", "value": 0.5}},
            {"bucketId": "g-session", "remaining": {"remainingFraction": 0.75}},
            {"bucketId": "g-5h-again", "remainingFraction": 0.1, "disabled": false}
        ]}]});
        let w = summary_windows(&summary);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].name.as_deref(), Some("Gemini"));
        assert_eq!(
            (w[0].kind, w[0].used_percent, w[0].minutes),
            (WindowKind::SevenDay, 75.0, Some(10_080))
        );
        assert_eq!(
            (w[1].kind, w[1].used_percent, w[1].minutes),
            (WindowKind::FiveHour, 50.0, Some(300))
        );
    }

    #[test]
    fn user_status() {
        let root = json!({"userStatus": {"cascadeModelConfigData": {"clientModelConfigs": [
            {"label": "Gemini 4 Neon", "quotaInfo": {"remainingFraction": 0.4, "resetTime": "2026-12-03T07:04:45Z"}},
            {"label": "No quota"},
            {"label": "Claude Opus", "quotaInfo": {"remainingFraction": 1}}
        ]}}});
        let w = user_status_windows(&root);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0].name.as_deref(), Some("Gemini 4 Neon"));
        assert!((w[0].used_percent - 60.0).abs() < 1e-9);
        assert_eq!(w[1].used_percent, 0.0);
        assert_eq!(w[1].resets_at_ms, None);
    }
}
