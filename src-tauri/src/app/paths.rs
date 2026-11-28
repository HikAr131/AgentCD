use std::path::{Path, PathBuf};

pub const DATA_FOLDER: &str = "AgentCD";

/// `%APPDATA%\AgentCD` on Windows, `~/Library/Application Support/AgentCD` on macOS,
/// `$XDG_DATA_HOME/AgentCD` elsewhere.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = home().map(|home| home.join("Library").join("Application Support"));
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|home| home.join(".local").join("share")));
    base.filter(|path| path.is_absolute())
        .map(|base| base.join(DATA_FOLDER))
}

/// The data folder, or `<temp>\AgentCD` when the platform folder is unknown. Startup and the
/// cleanup helper both use this, so "clear data" removes what was written.
pub fn data_dir_or_temp() -> PathBuf {
    data_dir().unwrap_or_else(|| std::env::temp_dir().join(DATA_FOLDER))
}

#[cfg(unix)]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn logs_dir(data: &Path) -> PathBuf {
    data.join("logs")
}

pub fn webview_dir(data: &Path) -> PathBuf {
    data.join("WebView2")
}

/// A data folder AgentCD may delete as a whole: absolute and named exactly `AgentCD`.
pub fn is_own_data_dir(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().and_then(|name| name.to_str()) == Some(DATA_FOLDER)
        && path
            .parent()
            .is_some_and(|parent| parent.parent().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_named_agentcd_counts_as_ours() {
        let root = tempfile::tempdir().unwrap();
        assert!(is_own_data_dir(&root.path().join("AgentCD")));
        assert!(!is_own_data_dir(&root.path().join("Other")));
        assert!(!is_own_data_dir(Path::new("AgentCD")));
        #[cfg(windows)]
        assert!(!is_own_data_dir(Path::new("C:\\AgentCD")));
    }
}
