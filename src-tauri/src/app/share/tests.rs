use super::*;
use serde_json::json;
use std::fs;

#[test]
fn modern_and_legacy_are_not_added_twice() {
    let dir = tempfile::tempdir().unwrap();
    let line = |ordinal, kind, payload| {
        json!({
            "timestamp":"2026-01-10T00:00:00Z","ordinal":ordinal,"type":kind,"payload":payload
        })
        .to_string()
    };
    let data = [
        line(0, "session_meta", json!({"id":"internal-id","subagent_history_start_ordinal":2})),
        line(1,"token_usage_record",json!({"usage":{"input_tokens":999}})),
        line(2,"turn_context",json!({"model":"gpt-5.4","cwd":"private-project"})),
        line(3,"token_usage_record",json!({"response_id":"internal-response","usage":{"input_tokens":1000,"cached_input_tokens":500,"output_tokens":200,"reasoning_output_tokens":10}})),
        line(4,"event_msg",json!({"type":"token_count","info":{"total_token_usage":{"input_tokens":1200,"total_tokens":1200}}})),
    ].join("\n");
    for n in 1..=2 {
        fs::write(dir.path().join(format!("rollout-{n}.jsonl")), &data).unwrap();
    }
    let mut scan = Scan::new(None, 0);
    logs::walk(dir.path(), SourceId::Codex, 0, &mut scan);
    let result = scan.finish();
    assert_eq!(result.rows.len(), 1);
    let row = &result.rows[0];
    assert_eq!((row.input, row.output, row.requests), (1000, 200, 1));
    assert!((row.cost.unwrap() - 0.004375).abs() < 1e-9);
    let json = serde_json::to_string(&result).unwrap();
    assert!(!json.contains("private") && !json.contains("internal"));
}

#[test]
fn legacy_rollouts_use_deltas_and_skip_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let data = [100,100,300].map(|n|json!({
        "timestamp":"2026-01-10T00:00:00Z","type":"event_msg","payload":{"type":"token_count",
        "info":{"total_token_usage":{"input_tokens":n,"total_tokens":n},"last_token_usage":{"input_tokens":50}}}
    }).to_string()).join("\n");
    fs::write(dir.path().join("rollout-a.jsonl"), data).unwrap();
    let mut scan = Scan::new(None, 0);
    logs::walk(dir.path(), SourceId::Codex, 0, &mut scan);
    let report = scan.finish();
    assert_eq!((report.rows[0].input, report.rows[0].requests), (250, 2));
    assert!(report.rows[0].cost.is_none());
}

#[test]
fn claude_merges_updates_and_only_returns_known_models() {
    let dir = tempfile::tempdir().unwrap();
    let data=[3,20,12].map(|n|json!({
        "timestamp":"2026-01-10T00:00:00Z","type":"assistant","message":{
        "id":"private","model":"private","content":"private","usage":{"input_tokens":12,"cache_read_input_tokens":24,"cache_creation_input_tokens":30,"output_tokens":n}}
    }).to_string()).join("\n");
    fs::write(dir.path().join("a.jsonl"), data).unwrap();
    let mut scan = Scan::new(None, 0);
    logs::walk(dir.path(), SourceId::Claude, 0, &mut scan);
    let report = scan.finish();
    let row = &report.rows[0];
    assert_eq!((row.input, row.output, row.requests), (66, 20, 1));
    assert!(row.cost.is_none() && row.model.is_none());
    assert!(!serde_json::to_string(&report).unwrap().contains("private"));
}

#[test]
fn agy_only_counts_completed_planner_usage_without_touching_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("00000000-1111-2222-3333-444444444444.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE steps(idx INTEGER,step_type INTEGER,status INTEGER,metadata BLOB);
        INSERT INTO steps VALUES (7,15,3,X'3A060880E2CFAA064A06100518032802');
        INSERT INTO steps VALUES (8,15,8,X'3A060880E2CFAA064A06100518032802');
        INSERT INTO steps VALUES (9,14,3,X'3A060880E2CFAA064A06100518032802');
        CREATE TABLE gen_metadata(idx INTEGER, data BLOB);
        INSERT INTO gen_metadata VALUES (1,X'10070A0A9A01076770742D352E34');",
    )
    .unwrap();
    drop(db);
    let before = fs::read(&path).unwrap();
    let mut scan = Scan::new(None, 0);
    agy::walk(dir.path(), &mut scan);
    let report = scan.finish();
    let row = &report.rows[0];
    assert_eq!((row.input, row.output, row.requests), (7, 3, 1));
    assert_eq!(row.model, Some("GPT-5.4"));
    assert_eq!(fs::read(path).unwrap(), before);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn first_entrypoint_classifies_all_messages_and_both_clients_share_deduplication() {
    let dir = tempfile::tempdir().unwrap();
    let reply = |id: &str| {
        json!({
            "timestamp":"2026-01-10T00:00:00Z","type":"assistant",
            "message":{"id":id,"model":"claude-opus-5-5","usage":{"input_tokens":100}}
        })
    };
    let write = |file: &str, lines: Vec<serde_json::Value>| {
        fs::write(
            dir.path().join(file),
            lines
                .iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .unwrap();
    };
    write(
        "a.jsonl",
        vec![
            reply("early"),
            json!({"type":"user","entrypoint":"claude-desktop-3p"}),
            json!({"entrypoint":"cli"}),
            reply("late"),
            reply("shared"),
        ],
    );
    write(
        "b.jsonl",
        vec![
            json!({"message":{"entrypoint":"claude-desktop"}}),
            json!({"entrypoint":"cli"}),
            json!({"entrypoint":"claude-desktop"}),
            reply("cli"),
            reply("shared"),
        ],
    );
    write("c.jsonl", vec![reply("legacy")]);
    write(
        "d.jsonl",
        vec![json!({"entrypoint":"claude-desktop"}), reply("desktop")],
    );
    let mut scan = Scan::new(None, 0);
    logs::walk(dir.path(), SourceId::Claude, 0, &mut scan);
    let result = scan.finish();
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0].source, Agent::ClaudeCode);
    assert_eq!(result.rows[1].source, Agent::ClaudeDesktop);
    assert!(result.rows[0].requests >= 2 && result.rows[1].requests >= 3);
    assert_eq!(result.rows.iter().map(|r| r.input).sum::<u64>(), 600);
    let serialized = serde_json::to_string(&result).unwrap();
    assert!(serialized.contains("claudeDesktop") && serialized.contains("claudeCode"));
    assert!(!serialized.contains("entrypoint"));
}

#[test]
fn a_missing_rate_does_not_erase_known_cost_in_the_same_model_day() {
    let mut scan = Scan::new(None, 0);
    for (key, tier) in [
        ("a", "other"),
        ("b", "standard"),
        ("c", "other"),
        ("d", "standard"),
    ] {
        scan.count(
            Agent::Codex,
            key.into(),
            Response {
                end: 1_780_000_000_000,
                start: None,
                tokens: Tokens {
                    input: 1000,
                    ..Default::default()
                },
                model: "gpt-5.4".into(),
                tier: tier.into(),
            },
        );
    }
    let report = scan.finish();
    assert_eq!(report.rows.len(), 1);
    let row = &report.rows[0];
    assert!(row.partial_cost);
    assert_eq!(row.requests, 4);
    assert_eq!(row.cost, Some(0.005));
}

#[test]
fn unknown_claude_speed_does_not_get_a_standard_rate() {
    let dir = tempfile::tempdir().unwrap();
    let line = json!({"timestamp":"2026-01-10T00:00:00Z","type":"assistant","message":{
        "id":"sample","model":"claude-opus-5-6","usage":{"input_tokens":1000,"speed":"other"}}});
    fs::write(dir.path().join("a.jsonl"), line.to_string()).unwrap();
    let mut scan = Scan::new(None, 0);
    logs::walk(dir.path(), SourceId::Claude, 0, &mut scan);
    assert!(scan.finish().rows[0].cost.is_none());
}

#[test]
fn unreadable_store_is_not_an_empty_store() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("conversations");
    fs::write(&file, b"not a directory").unwrap();
    let mut scan = Scan::new(None, 0);
    agy::walk(&file, &mut scan);
    assert!(scan.partial);
}

#[test]
#[ignore = "Explicit local smoke test, no identifiers or counts printed"]
fn local_smoke() {
    let report = collect(
        None,
        SourceToggles {
            codex: true,
            claude: true,
            antigravity: true,
        },
        next_request(),
        None,
    )
    .unwrap();
    for source in [
        Agent::ClaudeDesktop,
        Agent::ClaudeCode,
        Agent::Codex,
        Agent::Antigravity,
    ] {
        let month = Local::now().format("%Y-%m").to_string();
        let rows: Vec<_> = report
            .rows
            .iter()
            .filter(|r| r.source == source && r.date.starts_with(&month))
            .collect();
        eprintln!(
            "{source:?} month_data={} model={} cost={} measured={} complete_prices={}",
            !rows.is_empty(),
            rows.iter()
                .any(|r| r.model.is_some() || !r.models.is_empty()),
            rows.iter().any(|r| r.cost.is_some()),
            rows.iter().any(|r| r.measured_ms > 0),
            !rows.is_empty() && rows.iter().all(|r| r.cost.is_some() && !r.partial_cost)
        );
    }
    let year = Local::now().format("%Y-").to_string();
    let mut annual = report.rows.iter().filter(|r| r.date.starts_with(&year));
    eprintln!(
        "Current year: has_amount={} has_gaps={}",
        annual.clone().any(|r| r.cost.is_some_and(|c| c > 0.0)),
        annual.any(|r| r.partial_cost || r.cost.is_none())
    );
    assert!(!report.rows.is_empty());
}
