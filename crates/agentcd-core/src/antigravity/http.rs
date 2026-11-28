//! A minimal blocking HTTP/1.1 client for 127.0.0.1 only: one POST, `Connection: close`, a hard
//! deadline, a body cap, and no redirects.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::error::{ReadError, ReadResult};
use crate::fsutil::find;
use crate::time::parse_http_date_ms;

const MAX_HEAD: usize = 16 * 1024;

#[derive(Debug)]
pub(crate) struct Response {
    pub status: u16,
    pub date_ms: Option<i64>,
    pub body: Vec<u8>,
}

fn io_error(error: &std::io::Error) -> ReadError {
    match error.kind() {
        ErrorKind::TimedOut | ErrorKind::WouldBlock => ReadError::Timeout,
        kind => ReadError::Io(format!("{kind:?}")),
    }
}

fn header_value_ok(value: &str) -> bool {
    !value.is_empty() && value.len() <= 4096 && value.bytes().all(|b| (0x21..0x7f).contains(&b))
}

struct Head {
    status: u16,
    date_ms: Option<i64>,
    content_length: Option<usize>,
    chunked: bool,
    body_start: usize,
}

fn parse_head(raw: &[u8]) -> ReadResult<Option<Head>> {
    let Some(end) = find(raw, b"\r\n\r\n") else {
        return if raw.len() > MAX_HEAD {
            Err(ReadError::format("response head too large"))
        } else {
            Ok(None)
        };
    };
    let text = std::str::from_utf8(&raw[..end])
        .map_err(|_| ReadError::format("response head not text"))?;
    let mut lines = text.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let mut parts = status_line.split(' ');
    if !parts.next().unwrap_or_default().starts_with("HTTP/1.") {
        return Err(ReadError::format("not an HTTP response"));
    }
    let status = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| ReadError::format("bad status"))?;
    let mut head = Head {
        status,
        date_ms: None,
        content_length: None,
        chunked: false,
        body_start: end + 4,
    };
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => {
                head.content_length = Some(
                    value
                        .parse()
                        .map_err(|_| ReadError::format("bad content-length"))?,
                );
            }
            "transfer-encoding" => head.chunked = value.to_ascii_lowercase().contains("chunked"),
            "date" => head.date_ms = parse_http_date_ms(value),
            _ => {}
        }
    }
    Ok(Some(head))
}

/// Decodes a chunked body; `Ok(None)` while incomplete.
fn dechunk(mut raw: &[u8], cap: usize) -> ReadResult<Option<Vec<u8>>> {
    let mut out = Vec::new();
    loop {
        let Some(line_end) = find(raw, b"\r\n") else {
            return Ok(None);
        };
        let size_text =
            std::str::from_utf8(&raw[..line_end]).map_err(|_| ReadError::format("bad chunk"))?;
        let size_text = size_text.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| ReadError::format("bad chunk size"))?;
        raw = &raw[line_end + 2..];
        if size == 0 {
            return Ok(Some(out));
        }
        // `size` comes from the peer: compare without adding to it, so a huge value cannot wrap.
        if size > cap.saturating_sub(out.len()) {
            return Err(ReadError::format("response too large"));
        }
        if raw.len().saturating_sub(2) < size {
            return Ok(None);
        }
        out.extend_from_slice(&raw[..size]);
        raw = &raw[size + 2..];
    }
}

/// The body when the response is complete; `at_eof` accepts a body delimited by the close.
fn complete(raw: &[u8], head: &Head, cap: usize, at_eof: bool) -> ReadResult<Option<Vec<u8>>> {
    let rest = &raw[head.body_start..];
    if head.chunked {
        return dechunk(rest, cap);
    }
    if let Some(len) = head.content_length {
        if len > cap {
            return Err(ReadError::format("response too large"));
        }
        return Ok((rest.len() >= len).then(|| rest[..len].to_vec()));
    }
    if rest.len() > cap {
        return Err(ReadError::format("response too large"));
    }
    Ok(at_eof.then(|| rest.to_vec()))
}

/// POSTs `body` to `http://127.0.0.1:<port><path>`. Any status is returned; the caller decides.
pub(crate) fn post(
    port: u16,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
    cap: usize,
) -> ReadResult<Response> {
    if port == 0 || !path.starts_with('/') || !path.bytes().all(|b| (0x21..0x7f).contains(&b)) {
        return Err(ReadError::format("bad request target"));
    }
    let deadline = Instant::now() + timeout;
    let remaining = || {
        deadline
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1))
    };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| io_error(&e))?;
    let mut request = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        if !header_value_ok(name) || !header_value_ok(value) {
            return Err(ReadError::format("bad request header"));
        }
        request.push_str(name);
        request.push_str(": ");
        request.push_str(value);
        request.push_str("\r\n");
    }
    request.push_str("\r\n");
    let mut bytes = request.into_bytes();
    bytes.extend_from_slice(body);
    stream
        .set_write_timeout(Some(remaining()))
        .map_err(|e| io_error(&e))?;
    stream.write_all(&bytes).map_err(|e| io_error(&e))?;

    let limit = MAX_HEAD + cap + cap / 8 + 1024;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut head: Option<Head> = None;
    loop {
        if Instant::now() >= deadline {
            return Err(ReadError::Timeout);
        }
        stream
            .set_read_timeout(Some(remaining()))
            .map_err(|e| io_error(&e))?;
        let n = match stream.read(&mut chunk) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(io_error(&e)),
        };
        raw.extend_from_slice(&chunk[..n]);
        if raw.len() > limit {
            return Err(ReadError::format("response too large"));
        }
        if head.is_none() {
            head = parse_head(&raw)?;
        }
        if let Some(h) = &head {
            if let Some(body) = complete(&raw, h, cap, n == 0)? {
                return Ok(Response {
                    status: h.status,
                    date_ms: h.date_ms,
                    body,
                });
            }
        }
        if n == 0 {
            return Err(ReadError::format("response ended early"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_body_decodes_and_refuses_hostile_sizes() {
        assert_eq!(
            dechunk(b"3\r\nabc\r\n0\r\n\r\n", 64).unwrap(),
            Some(b"abc".to_vec())
        );
        assert_eq!(dechunk(b"3\r\nab", 64).unwrap(), None);
        // A chunk size near usize::MAX must fail cleanly instead of overflowing.
        assert!(dechunk(b"ffffffffffffffff\r\nabc\r\n", 64).is_err());
        assert!(dechunk(b"fffffffffffffffe\r\n", usize::MAX)
            .unwrap()
            .is_none());
        assert!(dechunk(b"41\r\n", 64).is_err());
    }
}
