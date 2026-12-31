use super::{Agent, Response, Scan, Tokens};
use agentcd_core::{time::parse_iso8601_ms, SourceId};
use memchr::{memchr, memmem};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufRead, BufReader},
    path::Path,
};

#[derive(Default, Deserialize, Clone, Copy)]
#[serde(default)]
struct Counts {
    input_tokens: u64,
    output_tokens: u64,
    total_tokens: u64,
    #[serde(alias = "cache_read_input_tokens")]
    cached_input_tokens: u64,
    #[serde(alias = "cache_creation_input_tokens")]
    cache_write_input_tokens: u64,
    cache_creation: Option<Creation>,
    speed: Option<Speed>,
}

#[derive(Default, Deserialize, Clone, Copy)]
struct Creation {
    #[serde(default)]
    ephemeral_1h_input_tokens: u64,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Speed {
    Fast,
    Standard,
    #[serde(other)]
    Unknown,
}

impl Counts {
    fn tokens(self, claude: bool) -> Tokens {
        let cached = self.cached_input_tokens;
        let write = self.cache_write_input_tokens;
        let mut input = self.input_tokens;
        if claude {
            input = input.saturating_add(cached).saturating_add(write);
        }
        Tokens {
            input,
            output: self.output_tokens,
            cached,
            write,
            hour: self
                .cache_creation
                .map_or(0, |c| c.ephemeral_1h_input_tokens.min(write)),
        }
    }

    fn delta(self, last: Self) -> Option<Self> {
        Some(Self {
            input_tokens: self.input_tokens.checked_sub(last.input_tokens)?,
            cached_input_tokens: self
                .cached_input_tokens
                .checked_sub(last.cached_input_tokens)?,
            cache_write_input_tokens: self
                .cache_write_input_tokens
                .checked_sub(last.cache_write_input_tokens)?,
            output_tokens: self.output_tokens.checked_sub(last.output_tokens)?,
            total_tokens: self.total_tokens.checked_sub(last.total_tokens)?,
            ..Self::default()
        })
    }
}

#[derive(Deserialize)]
struct Legacy {
    total_token_usage: Counts,
    last_token_usage: Option<Counts>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Payload {
    r#type: Option<String>,
    model: Option<String>,
    id: Option<String>,
    thread_id: Option<String>,
    response_id: Option<String>,
    usage: Option<Counts>,
    info: Option<Legacy>,
    subagent_history_start_ordinal: Option<u64>,
    service_tier: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    timestamp: String,
    r#type: String,
    ordinal: Option<u64>,
    payload: Option<Payload>,
    message: Option<Payload>,
    #[serde(rename = "requestId")]
    request_id: Option<String>,
    uuid: Option<String>,
}

#[derive(Deserialize)]
struct Origin {
    entrypoint: String,
}

#[derive(Default)]
struct Log {
    claude: Option<Agent>,
    thread: String,
    created: Option<i64>,
    ordinal: Option<u64>,
    modern: bool,
    previous: Option<Counts>,
    model: String,
    tier: String,
    start: Option<i64>,
    messages: HashMap<String, Response>,
}

impl Log {
    fn line(&mut self, bytes: &[u8], source: SourceId, scan: &mut Scan) {
        // The first top-level entrypoint applies to the entire file, even on a non-usage line.
        if source == SourceId::Claude
            && self.claude.is_none()
            && memmem::find(bytes, b"\"entrypoint\"").is_some()
        {
            if let Ok(origin) = serde_json::from_slice::<Origin>(bytes) {
                self.claude = Some(if origin.entrypoint.starts_with("claude-desktop") {
                    Agent::ClaudeDesktop
                } else {
                    Agent::ClaudeCode
                });
            }
        }
        let keys: &[&[u8]] = if source == SourceId::Claude {
            &[b"\"assistant\"", b"\"api-request\""]
        } else {
            &[
                b"\"token_usage_record\"",
                b"\"token_count\"",
                b"\"turn_context\"",
                b"\"session_meta\"",
                b"\"task_started\"",
                b"\"task_complete\"",
            ]
        };
        let prefix = &bytes[..bytes.len().min(512)];
        if !keys.iter().any(|key| memmem::find(prefix, key).is_some())
            && !(source == SourceId::Claude && memmem::find(bytes, b"\"usage\"").is_some())
        {
            return;
        }
        let Ok(e) = serde_json::from_slice::<Entry>(bytes) else {
            return;
        };
        let Some(end) = parse_iso8601_ms(&e.timestamp) else {
            return;
        };
        if source == SourceId::Claude {
            if e.r#type == "api-request" {
                self.start = Some(end);
            }
            if e.r#type != "assistant" {
                return;
            }
            let Some(p) = e.message else { return };
            let Some(id) =
                p.id.or(e.request_id)
                    .or(e.uuid)
                    .filter(|id| !id.is_empty() && id.len() <= 512)
            else {
                return;
            };
            let Some(counts) = p.usage else { return };
            let model = p.model.unwrap_or_default();
            if model == "<synthetic>" || model.len() > 256 {
                return;
            }
            let t = counts.tokens(true);
            let item = self.messages.entry(id).or_insert_with(|| Response {
                end,
                start: self.start.take(),
                model,
                tokens: t,
                tier: String::new(),
            });
            match counts.speed {
                Some(Speed::Unknown) => item.tier = "unknown".into(),
                Some(Speed::Fast) if item.tier.is_empty() => item.tier = "fast".into(),
                _ => {}
            }
            item.end = item.end.max(end);
            let prev = &mut item.tokens;
            prev.input = prev.input.max(t.input);
            prev.output = prev.output.max(t.output);
            prev.cached = prev.cached.max(t.cached);
            prev.write = prev.write.max(t.write);
            prev.hour = prev.hour.max(t.hour);
            return;
        }
        let Some(p) = e.payload else { return };
        if self
            .created
            .is_some_and(|start| end < start.saturating_sub(2000))
            || e.ordinal
                .zip(self.ordinal)
                .is_some_and(|(n, start)| n < start)
        {
            return;
        }
        let (id, counts) = match (e.r#type.as_str(), p.r#type.as_deref()) {
            ("session_meta", _) if self.created.is_none() => {
                self.created = Some(end);
                self.ordinal = p.subagent_history_start_ordinal;
                if let Some(id) = p.id {
                    self.thread = id;
                }
                return;
            }
            ("turn_context", _) => {
                self.model = p.model.unwrap_or_default();
                self.tier = p.service_tier.unwrap_or_default();
                return;
            }
            ("event_msg", Some("task_started")) => {
                self.start = Some(end);
                return;
            }
            ("event_msg", Some("task_complete")) => {
                self.start = None;
                return;
            }
            ("token_usage_record", _) => {
                let Some(usage) = p.usage else { return };
                self.modern = true;
                let id = p
                    .response_id
                    .filter(|id| !id.is_empty())
                    .unwrap_or_else(|| {
                        format!("{}:{end}", p.thread_id.as_deref().unwrap_or(&self.thread))
                    });
                (id, usage)
            }
            ("event_msg", Some("token_count")) if !self.modern => {
                let Some(info) = p.info else { return };
                let total = info.total_token_usage;
                if self
                    .previous
                    .is_some_and(|last| last.total_tokens == total.total_tokens)
                {
                    return;
                }
                let usage = match self.previous.replace(total) {
                    Some(last) => total.delta(last).or(info.last_token_usage),
                    None => info.last_token_usage.or(Some(total)),
                };
                let Some(usage) = usage else { return };
                (
                    format!("legacy:{}:{}", self.thread, total.total_tokens),
                    usage,
                )
            }
            _ => return,
        };
        scan.count(
            Agent::Codex,
            id,
            Response {
                end,
                start: self.start.take(),
                tokens: counts.tokens(false),
                model: p.model.unwrap_or_else(|| self.model.clone()),
                tier: p.service_tier.unwrap_or_else(|| self.tier.clone()),
            },
        );
    }
}

const MAX_LINE: usize = 8 * 1024 * 1024;

fn read_lines(mut reader: impl BufRead, mut line: impl FnMut(&[u8]) -> bool) -> io::Result<bool> {
    let mut buf = Vec::new();
    let mut oversized = false;
    let mut complete = true;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        let end = memchr(b'\n', chunk);
        let n = end.unwrap_or(chunk.len());
        if buf.len() + n > MAX_LINE {
            oversized = true;
            complete = false;
        } else if !oversized {
            buf.extend_from_slice(&chunk[..n]);
        }
        reader.consume(n + usize::from(end.is_some()));
        if end.is_some() {
            if !oversized && !line(&buf) {
                return Ok(false);
            }
            buf.clear();
            oversized = false;
        }
    }
    if !buf.is_empty() && !oversized {
        line(&buf);
    }
    Ok(complete)
}

fn parse(path: &Path, name: &str, source: SourceId, scan: &mut Scan) -> io::Result<()> {
    let mut reader = BufReader::with_capacity(128 * 1024, File::open(path)?);
    let mut log = Log {
        thread: name.trim_end_matches(".zst").into(),
        ..Log::default()
    };
    let mut line = |bytes: &[u8]| {
        log.line(bytes, source, scan);
        !scan.cancelled()
    };
    let mut complete = true;
    if name.ends_with(".zst") {
        while !reader.fill_buf()?.is_empty() {
            let decoder =
                ruzstd::decoding::StreamingDecoder::new(&mut reader).map_err(io::Error::other)?;
            if !read_lines(BufReader::new(decoder), &mut line)? {
                complete = false;
                break;
            }
        }
    } else {
        complete = read_lines(reader, &mut line)?;
    }
    scan.partial |= !complete;
    for (id, item) in log.messages {
        scan.claude(log.claude.unwrap_or(Agent::ClaudeCode), id, item);
    }
    Ok(())
}

pub(super) fn walk(root: &Path, source: SourceId, depth: u8, scan: &mut Scan) {
    if depth > 9 || scan.cancelled() || !root.is_absolute() || root.is_symlink() {
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) => {
            scan.partial |= e.kind() != io::ErrorKind::NotFound;
            return;
        }
    };
    for entry in entries.flatten() {
        if scan.cancelled() {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            scan.partial = true;
            continue;
        };
        if kind.is_dir() {
            walk(&entry.path(), source, depth + 1, scan);
        } else if kind.is_file() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let matches = match source {
                SourceId::Codex => {
                    name.starts_with("rollout-")
                        && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
                }
                SourceId::Claude => name.ends_with(".jsonl"),
                _ => false,
            };
            if matches && scan.recent(&entry.path()) {
                if parse(&entry.path(), &name, source, scan).is_err() {
                    scan.partial = true
                }
                scan.progress();
            }
        }
    }
}
