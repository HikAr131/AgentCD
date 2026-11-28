//! "Clear data and quit": the app starts a copy of itself in cleanup mode and exits; the copy waits
//! for it (and its WebView2 processes) to go away, then deletes the data folder.
use crate::app::paths;
use std::{path::Path, thread, time::Duration};

const FLAG: &str = "--cleanup-data";
const WAIT_FLAG: &str = "--wait-pid";

pub fn spawn_helper() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = std::process::Command::new(exe);
    command.args([FLAG, WAIT_FLAG, &std::process::id().to_string()]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }
    command.spawn().map(|_| ())
}

#[cfg(windows)]
fn wait_for(pid: u32) {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(handle, 30_000);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(unix)]
fn wait_for(pid: u32) {
    for _ in 0..60 {
        let alive = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|status| status.success());
        if !alive {
            return;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn remove(data: &Path) -> bool {
    if !paths::is_own_data_dir(data) {
        return false;
    }
    for _ in 0..20 {
        match std::fs::remove_dir_all(data) {
            Ok(()) => return true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return true,
            Err(_) => thread::sleep(Duration::from_millis(500)),
        }
    }
    false
}

/// Returns an exit code when the process was started in cleanup mode.
pub fn run_if_requested(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(FLAG) {
        return None;
    }
    let pid = args
        .windows(2)
        .find(|pair| pair[0] == WAIT_FLAG)
        .and_then(|pair| pair[1].parse::<u32>().ok());
    if let Some(pid) = pid {
        wait_for(pid);
    }
    // WebView2 child processes can outlive the app by a moment.
    thread::sleep(Duration::from_millis(800));
    Some(if remove(&paths::data_dir_or_temp()) {
        0
    } else {
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_cleanup_flag_triggers_it() {
        assert_eq!(run_if_requested(&["agentcd".into()]), None);
        assert_eq!(
            run_if_requested(&["agentcd".into(), "--autostart".into()]),
            None
        );
    }

    #[test]
    fn refuses_folders_that_are_not_ours() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("Other");
        std::fs::create_dir_all(&other).unwrap();
        assert!(!remove(&other));
        assert!(other.exists());
        let ours = dir.path().join("AgentCD");
        std::fs::create_dir_all(ours.join("logs")).unwrap();
        assert!(remove(&ours));
        assert!(!ours.exists());
    }
}
