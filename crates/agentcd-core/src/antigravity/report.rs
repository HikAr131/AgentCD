//! agy's own usage report (`agy -p /usage --output-format json`).

use serde_json::Value;

use super::summary::summary_windows;
use crate::error::{ReadError, ReadResult};
use crate::model::{Origin, Snapshot, SourceId};

/// Parses the report's standard output. It must be a JSON object with `status == "SUCCESS"`,
/// `command.name == "usage"` and an object `command.data`; a report without a window is no data.
pub fn parse_report(stdout: &[u8], observed_ms: i64) -> ReadResult<Snapshot> {
    let text = stdout.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(stdout);
    let report: Value =
        serde_json::from_slice(text).map_err(|_| ReadError::format("report is not JSON"))?;
    let report = report
        .as_object()
        .ok_or_else(|| ReadError::format("report is not an object"))?;
    if report.get("status").and_then(Value::as_str) != Some("SUCCESS") {
        return Err(ReadError::format("report status is not SUCCESS"));
    }
    let command = report
        .get("command")
        .and_then(Value::as_object)
        .ok_or_else(|| ReadError::format("report has no command"))?;
    if command.get("name").and_then(Value::as_str) != Some("usage") {
        return Err(ReadError::format("report is not a usage report"));
    }
    let data = command
        .get("data")
        .filter(|d| d.is_object())
        .ok_or_else(|| ReadError::format("report has no data"))?;
    let windows = summary_windows(data);
    if windows.is_empty() {
        return Err(ReadError::NoData);
    }
    Ok(Snapshot::new(
        SourceId::Antigravity,
        Origin::AgyReport,
        observed_ms,
        None,
        windows,
    ))
}
