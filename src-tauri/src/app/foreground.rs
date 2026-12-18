//! Resolve only the identity needed to choose a floating gauge. Never keep the foreground PID or path.
use agentcd_core::{process, OwnPids, SourceId};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Front {
    Source(SourceId),
    Own,
    Other,
}

#[cfg(windows)]
fn foreground_pid() -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    // SAFETY: the handle is borrowed from the window manager; only the output PID is written.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() || GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 {
            return None;
        }
    }
    (pid != 0).then_some(pid)
}

#[cfg(target_os = "macos")]
fn foreground_pid() -> Option<u32> {
    let app = objc2_app_kit::NSWorkspace::sharedWorkspace().frontmostApplication()?;
    u32::try_from(app.processIdentifier())
        .ok()
        .filter(|pid| *pid != 0)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn foreground_pid() -> Option<u32> {
    None
}

fn desktop(name: &str) -> Option<SourceId> {
    match name.to_ascii_lowercase().as_str() {
        "codex" | "codex.exe" => Some(SourceId::Codex),
        "claude" | "claude.exe" => Some(SourceId::Claude),
        "antigravity" | "antigravity.exe" => Some(SourceId::Antigravity),
        _ => None,
    }
}

pub(super) fn current(commands: &OwnPids) -> Front {
    let Some(pid) = foreground_pid() else {
        return Front::Other;
    };
    if pid == std::process::id() {
        return Front::Own;
    }
    let Some(source) = process::exe_path(pid).and_then(|path| desktop(path.file_name()?.to_str()?))
    else {
        return Front::Other;
    };
    if !process::independent_of(pid, &commands.snapshot()) || foreground_pid() != Some(pid) {
        return Front::Other;
    }
    Front::Source(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_desktop_executables_match() {
        for name in [
            "cmd.exe",
            "pwsh.exe",
            "WindowsTerminal.exe",
            "Terminal",
            "Safari",
            "Code.exe",
            "Chrome.exe",
            "agy.exe",
            "language_server_windows_x64.exe",
            "Antigravity Helper",
            "codex-x86_64-pc-windows-msvc.exe",
            "claude-helper",
            "",
        ] {
            assert_eq!(desktop(name), None);
        }
        assert_eq!(desktop("CODEX.EXE"), Some(SourceId::Codex));
        assert_eq!(desktop("Claude"), Some(SourceId::Claude));
        assert_eq!(desktop("Antigravity.exe"), Some(SourceId::Antigravity));
    }
}
