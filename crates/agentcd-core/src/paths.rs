//! Where each agent keeps its records on this platform. Every reader takes explicit paths; these
//! functions only supply the defaults.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

fn non_empty_var(name: &str) -> Option<OsString> {
    env::var_os(name).filter(|v| !v.is_empty())
}

/// The user's home folder: `%USERPROFILE%` on Windows, `$HOME` elsewhere.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(profile) = non_empty_var("USERPROFILE") {
            return Some(PathBuf::from(profile));
        }
        let drive = non_empty_var("HOMEDRIVE")?;
        let path = non_empty_var("HOMEPATH")?;
        let mut joined = PathBuf::from(drive);
        joined.push(path);
        Some(joined)
    }
    #[cfg(not(windows))]
    {
        non_empty_var("HOME").map(PathBuf::from)
    }
}

/// `$CODEX_HOME`, else `~/.codex`.
pub fn codex_home() -> Option<PathBuf> {
    non_empty_var("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| home_dir().map(|h| h.join(".codex")))
}

/// Claude Desktop's Chromium HTTP cache folder (`…/Claude/Cache/Cache_Data`).
pub fn claude_desktop_cache_dir() -> Option<PathBuf> {
    claude_desktop_dir().map(|d| d.join("Cache").join("Cache_Data"))
}

fn claude_desktop_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        non_empty_var("APPDATA").map(|a| PathBuf::from(a).join("Claude"))
    }
    #[cfg(target_os = "macos")]
    {
        home_dir().map(|h| h.join("Library").join("Application Support").join("Claude"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        non_empty_var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home_dir().map(|h| h.join(".config")))
            .map(|c| c.join("Claude"))
    }
}

/// Claude Code's global config: `$CLAUDE_CONFIG_DIR/.claude.json`, else `~/.claude.json`.
pub fn claude_code_config_file() -> Option<PathBuf> {
    non_empty_var("CLAUDE_CONFIG_DIR")
        .map(|d| PathBuf::from(d).join(".claude.json"))
        .or_else(|| home_dir().map(|h| h.join(".claude.json")))
}

/// `~/.gemini`, which holds Antigravity's daemon files.
pub fn gemini_home() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".gemini"))
}

#[cfg(windows)]
const AGY_FILE: &str = "agy.exe";
#[cfg(not(windows))]
const AGY_FILE: &str = "agy";

/// The fixed places agy's installer uses, in lookup order (PATH is searched by [`find_agy`]).
pub fn agy_fixed_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    if let Some(local) = non_empty_var("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("agy").join("bin").join(AGY_FILE));
    }
    if let Some(home) = home_dir() {
        out.push(home.join(".local").join("bin").join(AGY_FILE));
    }
    out
}

/// Every candidate, fixed places first, then each `PATH` entry.
pub fn agy_candidates() -> Vec<PathBuf> {
    let mut out = agy_fixed_candidates();
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            if dir.as_os_str().is_empty() || !dir.is_absolute() {
                continue;
            }
            let candidate = dir.join(AGY_FILE);
            if !out.contains(&candidate) {
                out.push(candidate);
            }
        }
    }
    out
}

/// A regular file that this user may execute.
pub fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// The first agy binary that exists.
pub fn find_agy() -> Option<PathBuf> {
    agy_candidates().into_iter().find(|p| is_executable_file(p))
}

/// The default locations on this computer, resolved once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Paths {
    pub codex_home: Option<PathBuf>,
    pub claude_desktop_cache: Option<PathBuf>,
    pub claude_code_config: Option<PathBuf>,
    pub gemini_home: Option<PathBuf>,
    pub agy_binary: Option<PathBuf>,
}

impl Paths {
    pub fn detect() -> Paths {
        Paths {
            codex_home: codex_home(),
            claude_desktop_cache: claude_desktop_cache_dir(),
            claude_code_config: claude_code_config_file(),
            gemini_home: gemini_home(),
            agy_binary: find_agy(),
        }
    }
}
