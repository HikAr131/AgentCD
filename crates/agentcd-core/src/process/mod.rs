//! Which agents are running, judged by executable name and path only. Nothing of another
//! process (memory, arguments, environment) is read.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::model::SourceId;

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix as sys;
#[cfg(windows)]
use windows as sys;

/// One process as the platform lists it.
#[derive(Debug, Clone)]
pub(crate) struct ProcessInfo {
    pub pid: u32,
    pub parent_pid: u32,
    /// Executable file name (`codex.exe`, `Claude`).
    pub name: String,
    /// Full executable path when the platform listing has it (macOS, Linux).
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    pub codex: bool,
    pub claude: bool,
    pub antigravity: bool,
}

impl Running {
    pub fn get(&self, source: SourceId) -> bool {
        match source {
            SourceId::Codex => self.codex,
            SourceId::Claude => self.claude,
            SourceId::Antigravity => self.antigravity,
        }
    }

    fn set(&mut self, source: SourceId) {
        match source {
            SourceId::Codex => self.codex = true,
            SourceId::Claude => self.claude = true,
            SourceId::Antigravity => self.antigravity = true,
        }
    }
}

fn stem(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    match lower.strip_suffix(".exe") {
        Some(s) => s.to_owned(),
        None => lower,
    }
}

const CODEX_TRIPLES: [&str; 4] = [
    "-pc-windows-msvc",
    "-apple-darwin",
    "-unknown-linux-musl",
    "-unknown-linux-gnu",
];

/// Whether the name needs the full path to be classified (`language_server*`).
pub(crate) fn needs_path(name: &str) -> bool {
    stem(name).starts_with("language_server")
}

/// The agent an executable belongs to.
/// - Codex: `codex` (CLI, desktop app incl. the Store build), or the npm build's `codex-<triple>`.
/// - Claude: `claude` (Claude Code and Claude Desktop).
/// - Antigravity: `agy`, `Antigravity…`, or `language_server*` whose path contains `antigravity`.
pub fn classify(name: &str, path: Option<&Path>) -> Option<SourceId> {
    let stem = stem(name);
    if stem == "codex"
        || (stem.starts_with("codex-") && CODEX_TRIPLES.iter().any(|t| stem.ends_with(t)))
    {
        return Some(SourceId::Codex);
    }
    if stem == "claude" {
        return Some(SourceId::Claude);
    }
    if stem == "agy" || stem.starts_with("antigravity") {
        return Some(SourceId::Antigravity);
    }
    if stem.starts_with("language_server") {
        let in_antigravity =
            path.is_some_and(|p| p.to_string_lossy().to_lowercase().contains("antigravity"));
        if in_antigravity {
            return Some(SourceId::Antigravity);
        }
    }
    None
}

/// `exclude` plus every process descending from one of them.
fn with_descendants(processes: &[ProcessInfo], exclude: &HashSet<u32>) -> HashSet<u32> {
    let mut out = exclude.clone();
    if out.is_empty() {
        return out;
    }
    for _ in 0..16 {
        let before = out.len();
        for p in processes {
            if p.pid != 0 && p.parent_pid != p.pid && out.contains(&p.parent_pid) {
                out.insert(p.pid);
            }
        }
        if out.len() == before {
            break;
        }
    }
    out
}

/// A foreground candidate must not be one of our own usage commands or their children.
pub fn independent_of(pid: u32, exclude: &HashSet<u32>) -> bool {
    if pid == 0 || exclude.contains(&pid) {
        return false;
    }
    if exclude.is_empty() {
        return true;
    }
    let processes = sys::list();
    processes.iter().any(|p| p.pid == pid) && !with_descendants(&processes, exclude).contains(&pid)
}

/// Which agents run now, ignoring `exclude` (AgentCD's own agy children) and their descendants.
pub fn running_agents(exclude: &HashSet<u32>) -> Running {
    let processes = sys::list();
    let excluded = with_descendants(&processes, exclude);
    let own = std::process::id();
    let mut running = Running::default();
    for p in &processes {
        if p.pid == own || excluded.contains(&p.pid) {
            continue;
        }
        let source = if needs_path(&p.name) {
            let path = p.path.clone().or_else(|| sys::exe_path(p.pid));
            classify(&p.name, path.as_deref())
        } else {
            classify(&p.name, None)
        };
        if let Some(source) = source {
            running.set(source);
        }
    }
    running
}

/// Whether a process with this id exists.
pub fn is_alive(pid: u32) -> bool {
    pid != 0 && sys::is_alive(pid)
}

/// The executable path of a process, when this user may query it.
pub fn exe_path(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    sys::exe_path(pid)
}

/// A live process whose executable is Antigravity's (agy, the IDE or its language server).
pub fn is_antigravity_process(pid: u32) -> bool {
    if !is_alive(pid) {
        return false;
    }
    let Some(path) = exe_path(pid) else {
        return false;
    };
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    classify(name, Some(&path)) == Some(SourceId::Antigravity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(classify("codex.exe", None), Some(SourceId::Codex));
        assert_eq!(classify("Codex.exe", p(r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1120.6357.0_x64__2p2nqsd0c76g0\app\Codex.exe").as_deref()), Some(SourceId::Codex));
        assert_eq!(classify("Codex", None), Some(SourceId::Codex));
        assert_eq!(
            classify("codex-x86_64-pc-windows-msvc.exe", None),
            Some(SourceId::Codex)
        );
        assert_eq!(
            classify("codex-aarch64-apple-darwin", None),
            Some(SourceId::Codex)
        );
        assert_eq!(classify("codex-windows-sandbox-service.exe", None), None);
        assert_eq!(classify("codex-code-mode-host.exe", None), None);
        assert_eq!(classify("claude.exe", None), Some(SourceId::Claude));
        assert_eq!(classify("Claude", None), Some(SourceId::Claude));
        assert_eq!(classify("claude-helper", None), None);
        assert_eq!(classify("agy.exe", None), Some(SourceId::Antigravity));
        assert_eq!(
            classify("Antigravity.exe", None),
            Some(SourceId::Antigravity)
        );
        assert_eq!(
            classify("language_server_macos_arm", p("/Applications/Antigravity.app/Contents/Resources/bin/language_server_macos_arm").as_deref()),
            Some(SourceId::Antigravity)
        );
        assert_eq!(
            classify(
                "language_server_windows_x64.exe",
                p(r"C:\tools\ls\language_server_windows_x64.exe").as_deref()
            ),
            None
        );
        assert_eq!(classify("language_server", None), None);
        assert_eq!(classify("node.exe", None), None);
    }

    #[test]
    fn descendants_are_excluded() {
        let procs = vec![
            ProcessInfo {
                pid: 10,
                parent_pid: 1,
                name: "agy.exe".into(),
                path: None,
            },
            ProcessInfo {
                pid: 11,
                parent_pid: 10,
                name: "agy.exe".into(),
                path: None,
            },
            ProcessInfo {
                pid: 12,
                parent_pid: 11,
                name: "language_server".into(),
                path: None,
            },
            ProcessInfo {
                pid: 20,
                parent_pid: 1,
                name: "agy.exe".into(),
                path: None,
            },
        ];
        let excluded = with_descendants(&procs, &HashSet::from([10]));
        assert_eq!(excluded, HashSet::from([10, 11, 12]));
        assert!(with_descendants(&procs, &HashSet::new()).is_empty());
    }

    #[test]
    fn live_process_checks() {
        let me = std::process::id();
        assert!(is_alive(me));
        assert!(!is_alive(0));
        assert!(exe_path(me).is_some());
        assert!(!is_antigravity_process(me));
        assert!(!is_alive(u32::MAX - 7));
        let _ = running_agents(&HashSet::new());
    }
}
