//! Runs agy's own usage report in a private, disposable sandbox folder.
//!
//! `agy --version` first (3 s, 4 KiB): older versions sent the slash command to the model and
//! spent quota. Then `agy -p /usage --output-format json --print-timeout 90s` (100 s, 1 MiB
//! stdout). Both run with stdin null, stderr discarded, no console window, a working folder that
//! is removed afterwards, `AGY_CLI_DISABLE_AUTO_UPDATE=true`, and `open` / `xdg-open` stubs first
//! on `PATH` (and in `BROWSER`) so a signed-out agy cannot open a browser.

use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::child::Supervised;
use super::report::parse_report;
use super::version::Version;
use crate::error::{ReadError, ReadResult};
use crate::fsutil::modified_ms;
use crate::model::Snapshot;
use crate::paths::is_executable_file;
use crate::time::now_ms;

pub const REPORT_ARGS: [&str; 6] = [
    "-p",
    "/usage",
    "--output-format",
    "json",
    "--print-timeout",
    "90s",
];

/// Time and output limits of the two runs.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub version_timeout: Duration,
    pub version_cap: usize,
    pub report_timeout: Duration,
    pub report_cap: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            version_timeout: Duration::from_secs(3),
            version_cap: 4 * 1024,
            report_timeout: Duration::from_secs(100),
            report_cap: 1 << 20,
        }
    }
}

/// Process ids of the agy children AgentCD itself started, shared with the process detector so
/// that our own report never counts as "agy is running". Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct OwnPids(Arc<Mutex<HashSet<u32>>>);

impl OwnPids {
    pub fn new() -> OwnPids {
        OwnPids::default()
    }

    pub fn snapshot(&self) -> HashSet<u32> {
        self.0.lock().map(|set| set.clone()).unwrap_or_default()
    }

    fn insert(&self, pid: u32) {
        if let Ok(mut set) = self.0.lock() {
            set.insert(pid);
        }
    }

    fn remove(&self, pid: u32) {
        if let Ok(mut set) = self.0.lock() {
            set.remove(&pid);
        }
    }
}

struct PidGuard<'a>(&'a OwnPids, u32);

impl Drop for PidGuard<'_> {
    fn drop(&mut self) {
        self.0.remove(self.1);
    }
}

/// A fresh private folder with the browser stubs; removed on drop.
struct Sandbox {
    dir: PathBuf,
    open_script: PathBuf,
}

static SANDBOX_SEQ: AtomicU32 = AtomicU32::new(0);

impl Sandbox {
    fn create() -> ReadResult<Sandbox> {
        let base = env::temp_dir();
        for _ in 0..16 {
            let seq = SANDBOX_SEQ.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0);
            let dir = base.join(format!(
                "agentcd-agy-{}-{nanos:08x}-{seq}",
                std::process::id()
            ));
            #[cfg(unix)]
            let builder = {
                use std::os::unix::fs::DirBuilderExt;
                let mut builder = fs::DirBuilder::new();
                builder.mode(0o700);
                builder
            };
            #[cfg(not(unix))]
            let builder = fs::DirBuilder::new();
            match builder.create(&dir) {
                Ok(()) => {
                    let sandbox = Sandbox {
                        open_script: dir.join(OPEN_SCRIPT),
                        dir,
                    };
                    sandbox.write_stubs()?;
                    return Ok(sandbox);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(ReadError::from_io(&e, ReadError::spawn("temp folder"))),
            }
        }
        Err(ReadError::spawn("temp folder"))
    }

    fn write_stubs(&self) -> ReadResult<()> {
        for name in STUB_NAMES {
            let path = self.dir.join(name);
            fs::write(&path, STUB_TEXT)
                .map_err(|e| ReadError::from_io(&e, ReadError::spawn("stub")))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
                    .map_err(|e| ReadError::from_io(&e, ReadError::spawn("stub")))?;
            }
        }
        Ok(())
    }

    fn path_env(&self) -> OsString {
        let mut dirs = vec![self.dir.clone()];
        if let Some(path) = env::var_os("PATH") {
            dirs.extend(env::split_paths(&path));
        }
        env::join_paths(dirs).unwrap_or_else(|_| self.dir.clone().into_os_string())
    }

    fn command(&self, binary: &Path, args: &[&str]) -> Command {
        let mut command = Command::new(binary);
        command
            .args(args)
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
            .env("BROWSER", &self.open_script)
            .env("PATH", self.path_env());
        command
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        for attempt in 0..5 {
            if fs::remove_dir_all(&self.dir).is_ok() || !self.dir.exists() {
                return;
            }
            thread::sleep(Duration::from_millis(50 * (attempt + 1)));
        }
    }
}

#[cfg(windows)]
const STUB_NAMES: [&str; 2] = ["open.cmd", "xdg-open.cmd"];
#[cfg(windows)]
const STUB_TEXT: &str = "@exit /b 1\r\n";
#[cfg(windows)]
const OPEN_SCRIPT: &str = "open.cmd";
#[cfg(not(windows))]
const STUB_NAMES: [&str; 2] = ["open", "xdg-open"];
#[cfg(not(windows))]
const STUB_TEXT: &str = "#!/bin/sh\nexit 1\n";
#[cfg(not(windows))]
const OPEN_SCRIPT: &str = "open";

/// Runs one command to completion and returns its stdout, killing the whole tree on timeout or
/// when stdout exceeds `cap`.
fn capture(
    mut command: Command,
    timeout: Duration,
    cap: usize,
    own: &OwnPids,
) -> ReadResult<Vec<u8>> {
    let mut child = Supervised::spawn(&mut command)?;
    let pid = child.pid();
    own.insert(pid);
    let _guard = PidGuard(own, pid);
    let stdout = child
        .take_stdout()
        .ok_or_else(|| ReadError::spawn("stdout"))?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        let ok = stdout.take(cap as u64 + 1).read_to_end(&mut buf).is_ok();
        let _ = tx.send((ok, buf));
    });
    let deadline = Instant::now() + timeout;
    let mut output: Option<Vec<u8>> = None;
    let mut exited = false;
    loop {
        if output.is_none() {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok((ok, buf)) => {
                    if buf.len() > cap {
                        child.kill_tree();
                        return Err(ReadError::format("output too large"));
                    }
                    if !ok {
                        child.kill_tree();
                        return Err(ReadError::Io("stdout".to_owned()));
                    }
                    output = Some(buf);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    child.kill_tree();
                    return Err(ReadError::spawn("stdout reader"));
                }
            }
        } else {
            thread::sleep(Duration::from_millis(20));
        }
        if !exited {
            match child.try_wait() {
                Ok(Some(_)) => {
                    exited = true;
                    // Descendants may still hold stdout open; they go with the tree.
                    child.kill_tree();
                }
                Ok(None) => {}
                Err(_) => {
                    child.kill_tree();
                    return Err(ReadError::spawn("wait"));
                }
            }
        }
        if exited {
            if let Some(out) = output.take() {
                return Ok(out);
            }
        }
        if Instant::now() >= deadline {
            child.kill_tree();
            return Err(ReadError::Timeout);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BinaryId {
    path: PathBuf,
    len: u64,
    modified_ms: i64,
}

impl BinaryId {
    fn of(binary: &Path) -> Option<BinaryId> {
        let path = fs::canonicalize(binary).ok()?;
        let meta = fs::metadata(&path).ok()?;
        Some(BinaryId {
            path,
            len: meta.len(),
            modified_ms: modified_ms(&meta),
        })
    }
}

/// Runs the report for one binary, remembering its version until the binary changes.
#[derive(Debug)]
pub struct AgyRunner {
    binary: PathBuf,
    own: OwnPids,
    limits: Limits,
    version: Option<(BinaryId, Version)>,
}

impl AgyRunner {
    pub fn new(binary: impl Into<PathBuf>, own: OwnPids) -> AgyRunner {
        AgyRunner {
            binary: binary.into(),
            own,
            limits: Limits::default(),
            version: None,
        }
    }

    pub fn with_limits(mut self, limits: Limits) -> AgyRunner {
        self.limits = limits;
        self
    }

    pub fn binary(&self) -> &Path {
        &self.binary
    }

    fn version_in(&mut self, sandbox: &Sandbox) -> ReadResult<Version> {
        let id = BinaryId::of(&self.binary).ok_or(ReadError::NotInstalled)?;
        if let Some((seen, version)) = &self.version {
            if *seen == id {
                return Ok(*version);
            }
        }
        let command = sandbox.command(&self.binary, &["--version"]);
        let out = capture(
            command,
            self.limits.version_timeout,
            self.limits.version_cap,
            &self.own,
        )?;
        let version = Version::parse(&out).ok_or(ReadError::Unsupported)?;
        self.version = Some((id, version));
        Ok(version)
    }

    /// The binary's version (`--version`, cached per binary).
    pub fn version(&mut self) -> ReadResult<Version> {
        if !is_executable_file(&self.binary) {
            return Err(ReadError::NotInstalled);
        }
        let sandbox = Sandbox::create()?;
        self.version_in(&sandbox)
    }

    /// Checks the version, then runs the report. Blocks for several seconds (about 8–10 s).
    pub fn run(&mut self) -> ReadResult<Snapshot> {
        if !is_executable_file(&self.binary) {
            return Err(ReadError::NotInstalled);
        }
        let sandbox = Sandbox::create()?;
        let version = self.version_in(&sandbox)?;
        if !version.is_supported() {
            return Err(ReadError::Unsupported);
        }
        let command = sandbox.command(&self.binary, &REPORT_ARGS);
        let out = capture(
            command,
            self.limits.report_timeout,
            self.limits.report_cap,
            &self.own,
        )?;
        parse_report(&out, now_ms())
    }
}

/// One-shot: version check and report for `binary`.
pub fn run_usage_report(binary: &Path, own: &OwnPids) -> ReadResult<Snapshot> {
    AgyRunner::new(binary, own.clone()).run()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for agy: a `.cmd` on Windows, a shell script elsewhere.
    fn fake_agy(dir: &Path, version: &str, report: &str, slow: bool) -> PathBuf {
        #[cfg(windows)]
        {
            let path = dir.join("agy.cmd");
            let report_file = dir.join("report.json");
            fs::write(&report_file, report).unwrap();
            let wait = if slow {
                "ping -n 30 127.0.0.1 >nul\r\n"
            } else {
                ""
            };
            let script = format!(
                "@echo off\r\nif \"%1\"==\"--version\" (\r\n  echo {version}\r\n  exit /b 0\r\n)\r\n{wait}type \"{}\"\r\n",
                report_file.display()
            );
            fs::write(&path, script).unwrap();
            path
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("agy");
            let report_file = dir.join("report.json");
            fs::write(&report_file, report).unwrap();
            let wait = if slow { "sleep 30\n" } else { "" };
            let script = format!(
                "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo {version}; exit 0; fi\n{wait}cat '{}'\n",
                report_file.display()
            );
            fs::write(&path, script).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path
        }
    }

    const REPORT: &str = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models",
        "buckets":[{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5,"reset_time":"2026-12-03T07:04:45Z"}]}]}}}"#;

    fn fast_limits() -> Limits {
        Limits {
            version_timeout: Duration::from_secs(10),
            report_timeout: Duration::from_secs(20),
            ..Limits::default()
        }
    }

    #[test]
    fn fake_binary_report_and_pid_bookkeeping() {
        let dir = tempfile::tempdir().unwrap();
        let agy = fake_agy(dir.path(), "1.5.18", REPORT, false);
        let own = OwnPids::new();
        let mut runner = AgyRunner::new(&agy, own.clone()).with_limits(fast_limits());
        let s = runner.run().unwrap();
        assert_eq!(s.windows.len(), 1);
        assert_eq!(s.windows[0].used_percent, 50.0);
        assert!(own.snapshot().is_empty(), "pids are released after the run");
        assert_eq!(runner.version().unwrap().to_string(), "1.5.18");
    }

    #[test]
    fn old_and_garbage_versions_refused() {
        let dir = tempfile::tempdir().unwrap();
        let old = fake_agy(dir.path(), "1.1.10", REPORT, false);
        let mut runner = AgyRunner::new(&old, OwnPids::new()).with_limits(fast_limits());
        assert_eq!(runner.run().err(), Some(ReadError::Unsupported));
        let dir = tempfile::tempdir().unwrap();
        let garbage = fake_agy(dir.path(), "agy-dev", REPORT, false);
        let mut runner = AgyRunner::new(&garbage, OwnPids::new()).with_limits(fast_limits());
        assert_eq!(runner.run().err(), Some(ReadError::Unsupported));
    }

    #[test]
    fn report_timeout_kills_the_tree() {
        let dir = tempfile::tempdir().unwrap();
        let agy = fake_agy(dir.path(), "1.5.18", REPORT, true);
        let limits = Limits {
            report_timeout: Duration::from_millis(1500),
            ..fast_limits()
        };
        let mut runner = AgyRunner::new(&agy, OwnPids::new()).with_limits(limits);
        let started = Instant::now();
        assert_eq!(runner.run().err(), Some(ReadError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn oversize_output_refused() {
        let dir = tempfile::tempdir().unwrap();
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(8000));
        let agy = fake_agy(dir.path(), "1.5.18", &big, false);
        let limits = Limits {
            report_cap: 4096,
            ..fast_limits()
        };
        let mut runner = AgyRunner::new(&agy, OwnPids::new()).with_limits(limits);
        assert!(matches!(runner.run(), Err(ReadError::Format(_))));
    }

    #[test]
    fn missing_binary() {
        let dir = tempfile::tempdir().unwrap();
        let mut runner = AgyRunner::new(dir.path().join("nope"), OwnPids::new());
        assert_eq!(runner.run().err(), Some(ReadError::NotInstalled));
    }

    #[test]
    fn sandbox_is_removed() {
        let sandbox = Sandbox::create().unwrap();
        let dir = sandbox.dir.clone();
        assert!(dir.join(OPEN_SCRIPT).is_file());
        drop(sandbox);
        assert!(!dir.exists());
    }
}
