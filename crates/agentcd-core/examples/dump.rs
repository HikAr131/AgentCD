//! Runs every reader against this computer's real locations and prints JSON.
//! `cargo run -p agentcd-core --example dump` (add `-- --no-agy` to skip the 8–10 s agy report).
//! Nothing sensitive is in the output: the readers never return ids, tokens or e-mail addresses,
//! and paths are printed relative to the home folder.

use std::path::Path;
use std::time::Instant;

use agentcd_core::{
    antigravity, claude_code, paths, plan, process, ClaudeCodeReader, ClaudeDesktopReader,
    CodexReader, OwnPids, Paths, ReadResult, ScanMode, Snapshot, SourceId,
};
use serde_json::{json, Value};

fn shown(path: Option<&Path>) -> Value {
    let Some(path) = path else {
        return Value::Null;
    };
    let text = path.display().to_string();
    match paths::home_dir() {
        Some(home) => {
            let home = home.display().to_string();
            match text.strip_prefix(&home) {
                Some(rest) => json!(format!("~{rest}")),
                None => json!(text),
            }
        }
        None => json!(text),
    }
}

fn outcome(result: ReadResult<Snapshot>, started: Instant) -> Value {
    let ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(snapshot) => {
            let display = snapshot
                .plan
                .as_deref()
                .and_then(|p| plan::display_plan(snapshot.source, p));
            json!({"ok": snapshot, "planDisplay": display, "elapsedMs": ms})
        }
        Err(error) => json!({"error": error.code(), "detail": error.to_string(), "elapsedMs": ms}),
    }
}

fn main() {
    let skip_agy = std::env::args().any(|a| a == "--no-agy");
    let paths = Paths::detect();
    let mut out = serde_json::Map::new();
    out.insert(
        "paths".into(),
        json!({
            "codexHome": shown(paths.codex_home.as_deref()),
            "claudeDesktopCache": shown(paths.claude_desktop_cache.as_deref()),
            "claudeCodeConfig": shown(paths.claude_code_config.as_deref()),
            "geminiHome": shown(paths.gemini_home.as_deref()),
            "agyBinary": shown(paths.agy_binary.as_deref()),
        }),
    );

    let started = Instant::now();
    let codex = match &paths.codex_home {
        Some(home) => CodexReader::new(home).read(true),
        None => Err(agentcd_core::ReadError::NotInstalled),
    };
    out.insert("codex".into(), outcome(codex, started));

    // Claude Code first: its weekly reset is the anchor for Desktop's plan history, as in the app.
    let code_started = Instant::now();
    let mut code_reader = paths.claude_code_config.as_ref().map(ClaudeCodeReader::new);
    let code_result = code_reader.as_mut().map(|reader| reader.read(true));
    let code_elapsed = code_started.elapsed();
    let anchor = code_reader
        .as_ref()
        .and_then(ClaudeCodeReader::weekly_anchor);

    let started = Instant::now();
    let (desktop, backend, quick) = match &paths.claude_desktop_cache {
        Some(dir) => {
            let mut reader = ClaudeDesktopReader::new(dir);
            reader.set_weekly_anchor(anchor);
            let full = reader.read(ScanMode::Full);
            let quick_started = Instant::now();
            let quick = reader.read(ScanMode::Quick).map(|s| s.observed_ms);
            let quick = json!({"observedMs": quick.ok(), "elapsedMs": quick_started.elapsed().as_millis() as u64});
            (full, reader.backend().map(|b| format!("{b:?}")), quick)
        }
        None => (
            Err(agentcd_core::ReadError::NotInstalled),
            None,
            Value::Null,
        ),
    };
    let mut desktop = outcome(desktop, started);
    desktop["backend"] = json!(backend);
    desktop["quickReread"] = quick;
    out.insert("claudeDesktop".into(), desktop);

    let started = Instant::now() - code_elapsed;
    let hint = paths
        .claude_code_config
        .as_deref()
        .and_then(claude_code::plan_hint);
    let code = code_result.unwrap_or(Err(agentcd_core::ReadError::NotInstalled));
    let mut code = outcome(code, started);
    code["planHintDisplay"] = json!(hint
        .as_deref()
        .and_then(|h| plan::display_plan(SourceId::Claude, h)));
    out.insert("claudeCode".into(), code);

    let started = Instant::now();
    let server = match &paths.gemini_home {
        Some(home) => antigravity::read_server(home),
        None => Ok(None),
    };
    out.insert(
        "antigravityServer".into(),
        match server {
            Ok(Some(snapshot)) => outcome(Ok(snapshot), started),
            Ok(None) => {
                json!({"none": "no live server", "elapsedMs": started.elapsed().as_millis() as u64})
            }
            Err(error) => outcome(Err(error), started),
        },
    );

    let own = OwnPids::new();
    if skip_agy {
        out.insert("antigravityReport".into(), json!({"skipped": true}));
    } else {
        let started = Instant::now();
        let report = match &paths.agy_binary {
            Some(binary) => {
                let mut runner = antigravity::AgyRunner::new(binary, own.clone());
                let version = runner.version().map(|v| v.to_string());
                let report = runner.run();
                let mut value = outcome(report, started);
                value["version"] = json!(version.ok());
                value
            }
            None => outcome(Err(agentcd_core::ReadError::NotInstalled), started),
        };
        out.insert("antigravityReport".into(), report);
    }

    let started = Instant::now();
    let running = process::running_agents(&own.snapshot());
    out.insert(
        "running".into(),
        json!({"agents": running, "elapsedMs": started.elapsed().as_millis() as u64}),
    );

    println!(
        "{}",
        serde_json::to_string_pretty(&Value::Object(out)).unwrap()
    );
}
