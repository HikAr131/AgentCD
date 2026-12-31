//! Agent Speed keeps daily rollups after the original transcripts expire.
//! Replace whole agent-days only. No file, host, user or project tables are read.
use super::{artwork, local_day, pricing, Agent, NaiveDate, Scan, SourceToggles, Usage};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Serialize)]
pub(super) struct Model {
    name: Option<&'static str>,
    output: u64,
    cost: Option<f64>,
}

pub(super) fn supplement(scan: &mut Scan, sources: &SourceToggles) {
    if scan.cancelled() || ![sources.codex, sources.claude, sources.antigravity].contains(&true) {
        return;
    }
    let Some(base) = artwork::data_dir().filter(|p| p.is_absolute()) else {
        return;
    };
    let dir = base.join("AgentSpeed");
    let file = dir.join("history.sqlite");
    if !artwork::metadata(&dir).is_some_and(|m| m.is_dir())
        || !artwork::metadata(&file).is_some_and(|m| m.is_file())
    {
        return;
    }
    if ["history.sqlite-wal", "history.sqlite-journal"]
        .iter()
        .any(|name| artwork::metadata(&dir.join(name)).is_some_and(|m| m.len() > 0))
    {
        scan.partial = true;
        return;
    }
    if read(&file, scan, sources).is_err() {
        scan.partial = true;
    }
}

fn count(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    let value: i64 = row.get(column)?;
    value
        .try_into()
        .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
}

fn cost(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Option<f64>> {
    Ok(row
        .get::<_, Option<i64>>(column)?
        .filter(|n| *n >= 0)
        .map(|n| n as f64 / 1e6))
}

fn read(path: &Path, scan: &mut Scan, sources: &SourceToggles) -> rusqlite::Result<()> {
    let Some(today) = local_day(scan.now) else {
        return Ok(());
    };
    let mut uri =
        url::Url::from_file_path(path).map_err(|_| rusqlite::Error::InvalidPath(path.into()))?;
    uri.set_query(Some("mode=ro&immutable=1"));
    let db = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    db.pragma_update(None, "trusted_schema", false)?;
    db.pragma_update(None, "query_only", true)?;
    // Agent Speed stores the sum of known prices alongside the unpriced request count.
    let mut totals = db.prepare(
        "SELECT day, SUM(input), SUM(output), SUM(requests), SUM(measured_output), SUM(measured_ms),
            SUM(CASE WHEN (input>0 OR output>0) AND cost_micro_usd>=0
                     AND unpriced_requests>=0 AND unpriced_requests<requests THEN cost_micro_usd END),
            MAX(CASE WHEN input>0 OR output>0 THEN 0 ELSE 1 END),
            MAX(CASE WHEN unpriced_requests=0 AND cost_micro_usd>=0 THEN 0 ELSE 1 END)
         FROM contributions WHERE source=?1 AND day<?2 AND requests>0 GROUP BY day")?;
    let mut models = db.prepare(
        "SELECT day, model, SUM(output), SUM(CASE WHEN cost_micro_usd>=0 THEN cost_micro_usd END)
         FROM contribution_models WHERE source=?1 AND day<?2 AND day>=?3 AND requests>0
            AND length(model)<=256 GROUP BY day,model",
    )?;
    let mut saved = BTreeMap::new();
    for (agent, id) in [
        (Agent::ClaudeCode, "claudeCode"),
        (Agent::ClaudeDesktop, "claudeDesktop"),
        (Agent::Codex, "codex"),
        (Agent::Antigravity, "antigravity"),
    ] {
        if scan.cancelled() {
            return Ok(());
        }
        if !sources.enabled(agent.source()) {
            continue;
        }
        let end = today.to_string();
        let mut rows = totals.query([id, &end])?;
        while let Some(row) = rows.next()? {
            let day: String = row.get(0)?;
            let Ok(date) = day.parse::<NaiveDate>() else {
                continue;
            };
            if date >= today || day != date.to_string() || day.as_str() < "2020-01-01" {
                continue;
            }
            if Some(date) < scan.since {
                scan.older = true;
                continue;
            }
            let (input, output, requests, measured_output, measured_ms): (u64, u64, u64, u64, u64) = (
                count(row, 1)?,
                count(row, 2)?,
                count(row, 3)?,
                count(row, 4)?,
                count(row, 5)?,
            );
            if input > 1_000_000_000_000_000
                || output > 1_000_000_000_000_000
                || measured_output > output
                || measured_ms > 1_000_000_000_000
                || requests > 1_000_000_000
            {
                scan.partial = true;
                continue;
            }
            let missing_tokens = row.get::<_, bool>(7)?;
            let cost = cost(row, 6)?;
            let partial_cost = missing_tokens || row.get::<_, bool>(8)?;
            saved.insert(
                (date, agent),
                Usage {
                    date: day,
                    source: agent,
                    missing_tokens,
                    model: None,
                    models: Vec::new(),
                    input,
                    output,
                    requests,
                    cost,
                    partial_cost,
                    measured_output,
                    measured_ms,
                },
            );
        }
        let start = scan.since.map(|d| d.to_string()).unwrap_or_default();
        let mut details = models.query([id, &end, &start])?;
        while let Some(row) = details.next()? {
            if scan.cancelled() {
                return Ok(());
            }
            let day: String = row.get(0)?;
            let Ok(date) = day.parse::<NaiveDate>() else {
                continue;
            };
            let Some(stats) = saved.get_mut(&(date, agent)) else {
                continue;
            };
            let name: String = row.get(1)?;
            let output = count(row, 2)?;
            let cost = cost(row, 3)?;
            if stats.models.len() < 512 && output <= stats.output {
                stats.models.push(Model {
                    name: pricing::display_name(&name),
                    output,
                    cost,
                });
            }
        }
    }
    scan.saved = saved;
    Ok(())
}

pub(super) fn merge(scan: &mut Scan) {
    if scan.saved.is_empty() {
        return;
    }
    let mut saved = std::mem::take(&mut scan.saved);
    // Never let a request-only rollup hide known raw tokens for the same day.
    let raw: BTreeSet<_> = scan
        .records
        .keys()
        .map(|(date, agent, _)| (*date, *agent))
        .collect();
    saved.retain(|day, row| row.input + row.output > 0 || !raw.contains(day));
    scan.records
        .retain(|(date, agent, _), _| !saved.contains_key(&(*date, *agent)));
    for ((date, agent), mut row) in saved {
        let output: u64 = row.models.iter().map(|m| m.output).sum();
        let cost: f64 = row.models.iter().filter_map(|m| m.cost).sum();
        if output != row.output || (cost - row.cost.unwrap_or_default()).abs() > 0.000001 {
            row.models.clear();
            scan.partial = true;
        }
        scan.records.insert((date, agent, None), row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_history_cost_survives_unpriced_requests_within_and_across_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE contributions(day,source,requests,input,output,measured_output,measured_ms,cost_micro_usd,unpriced_requests);
            CREATE TABLE contribution_models(day,source,requests,model,output,cost_micro_usd);
            INSERT INTO contributions VALUES
            ('2026-01-01','codex',3,90,50,0,0,500000,1),
            ('2026-01-01','codex',2,20,20,0,0,200000,0),
            ('2026-01-01','codex',1,10,10,0,0,NULL,NULL),
            ('2026-01-02','codex',1,10,10,0,0,0,1);
            INSERT INTO contribution_models VALUES
            ('2026-01-01','codex',5,'gpt-5.4',70,700000),
            ('2026-01-01','codex',1,'unknown',10,NULL),
            ('2026-01-02','codex',1,'unknown',10,0);").unwrap();
        drop(db);
        let mut scan = Scan::new(None, 0);
        scan.now = 1_780_000_000_000;
        read(
            &path,
            &mut scan,
            &SourceToggles {
                codex: true,
                claude: false,
                antigravity: false,
            },
        )
        .unwrap();
        let report = scan.finish();
        assert!(!report.partial);
        assert_eq!(report.rows.len(), 2);
        let first = &report.rows[0];
        assert_eq!(
            (first.cost, first.requests, first.output),
            (Some(0.7), 6, 80)
        );
        assert!(first.partial_cost);
        assert_eq!(first.models.len(), 2);
        assert!(report.rows[1].cost.is_none() && report.rows[1].partial_cost);
    }

    #[test]
    fn past_agent_days_replace_raw_once_without_losing_current_or_missing_days() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE contributions(day,source,requests,input,output,measured_output,measured_ms,cost_micro_usd,unpriced_requests);
            CREATE TABLE contribution_models(day,source,requests,model,output,cost_micro_usd);
            INSERT INTO contributions VALUES
            ('2026-02-01','claudeCode',2,400,60,20,500,500000,0),
            ('2026-02-01','claudeDesktop',3,0,0,0,0,0,0),
            ('2026-01-31','claudeDesktop',4,0,0,0,0,0,0),
            ('2026-01-31','claudeDesktop',1,10,2,0,0,15000,0),
            ('2026-02-02','claudeCode',2,0,0,0,0,0,0),
            ('2026-02-01','codex',9,500,20,0,0,1,0),
            ('2026-02-03','claudeCode',3,500,20,0,0,1,0);
            INSERT INTO contribution_models VALUES
            ('2026-02-01','claudeCode',1,'claude-opus-5-5',40,400000),
            ('2026-02-01','claudeCode',1,'private-name',20,100000);").unwrap();
        drop(db);
        let before = std::fs::read(&path).unwrap();
        let mut scan = Scan::new(None, 0);
        let today = NaiveDate::from_ymd_opt(2026, 2, 3).unwrap();
        scan.now = today
            .and_hms_opt(11, 0, 0)
            .unwrap()
            .and_local_timezone(chrono::Local)
            .unwrap()
            .timestamp_millis();
        for day in ["2026-02-01", "2026-02-02", "2026-02-03"] {
            let date = day.parse::<NaiveDate>().unwrap();
            scan.records.insert(
                (date, Agent::ClaudeCode, None),
                Usage {
                    date: day.into(),
                    source: Agent::ClaudeCode,
                    missing_tokens: false,
                    model: None,
                    models: Vec::new(),
                    input: 100,
                    output: 10,
                    requests: 1,
                    measured_ms: 0,
                    measured_output: 0,
                    cost: None,
                    partial_cost: true,
                },
            );
        }
        read(
            &path,
            &mut scan,
            &SourceToggles {
                codex: false,
                claude: true,
                antigravity: false,
            },
        )
        .unwrap();
        let sample = || super::super::Response {
            end: NaiveDate::from_ymd_opt(2026, 2, 1)
                .unwrap()
                .and_hms_opt(10, 0, 0)
                .unwrap()
                .and_local_timezone(chrono::Local)
                .unwrap()
                .timestamp_millis(),
            start: None,
            tokens: super::super::Tokens {
                input: 600,
                ..Default::default()
            },
            model: "claude-opus-5-5".into(),
            tier: String::new(),
        };
        scan.claude(Agent::ClaudeDesktop, "copied".into(), sample());
        scan.claude(Agent::ClaudeCode, "copied".into(), sample());
        let report = scan.finish();
        assert_eq!(report.rows.len(), 5);
        assert!(report.rows[0].missing_tokens && report.rows[0].partial_cost);
        assert_eq!(report.rows[0].cost, Some(0.015));
        assert_eq!(report.rows[0].requests, 5);
        assert_eq!(report.rows[1].cost, Some(0.5));
        assert!(!report.rows[1].partial_cost);
        assert_eq!(report.rows[1].models.len(), 2);
        assert_eq!(report.rows[2].source, Agent::ClaudeDesktop);
        assert_eq!(report.rows[2].requests, 3);
        assert!(report.rows[2].cost.is_none());
        assert_eq!(report.rows.iter().map(|r| r.input).sum::<u64>(), 610);
        assert!(!serde_json::to_string(&report)
            .unwrap()
            .contains("private-name"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
