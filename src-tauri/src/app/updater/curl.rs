//! macOS: the manifest comes through the system's `/usr/bin/curl` (no shell, no curlrc, HTTPS only,
//! no redirects followed, size and time limited). Packages are never downloaded here.
use super::{manifest::Channel, NetError};
use std::{
    io::Read,
    process::{Command, Stdio},
};

const CURL: &str = "/usr/bin/curl";

pub fn get(channel: &Channel, url: &str, limit: u64) -> Result<Vec<u8>, NetError> {
    if !channel.allow(url, false, false) {
        return Err(NetError::Untrusted);
    }
    // The loopback test channel of development builds is plain HTTP.
    let protocol = if channel.test { "=http" } else { "=https" };
    let limit_text = limit.to_string();
    let mut child = Command::new(CURL)
        .args([
            // Must come first: ignore ~/.curlrc.
            "-q",
            "-sS",
            "-f",
            "--proto",
            protocol,
            "--proto-redir",
            protocol,
            "--max-redirs",
            "5",
            "--max-filesize",
            &limit_text,
            "--max-time",
            "20",
            url,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| NetError::Failed)?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or(NetError::Failed)
        .and_then(|stdout| {
            stdout
                .take(limit + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| NetError::Failed)
        });
    if read.is_err() || bytes.len() as u64 > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(if read.is_err() {
            NetError::Failed
        } else {
            NetError::TooLarge
        });
    }
    match child.wait() {
        Ok(status) if status.success() => Ok(bytes),
        _ => Err(NetError::Failed),
    }
}
