//! Windows: installs the WebView2 Runtime when this computer has none, with Microsoft's signed
//! Evergreen Bootstrapper embedded unmodified (assets/webview2/README.md).
//!
//! AgentCD runs as the user. When the runtime is missing it starts itself elevated once
//! (`--install-webview2`, one UAC prompt); that copy stages the bootstrapper in a new folder under
//! Program Files (only administrators can write there; the bootstrapper delay-loads version.dll
//! from its own folder), runs it with Microsoft's own progress window, cleans up and exits.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

pub const BOOTSTRAPPER: &[u8] =
    include_bytes!("../../../assets/webview2/MicrosoftEdgeWebview2Setup.exe");
pub const FILE_NAME: &str = "MicrosoftEdgeWebview2Setup.exe";
pub const INSTALL_FLAG: &str = "--install-webview2";
const PROGRAM_FOLDER: &str = "AgentCD";
const DOWNLOAD_PAGE: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";
const TIMEOUT: Duration = Duration::from_secs(15 * 60);
const FILE_SHARE_READ: u32 = 1;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

pub trait Runtime {
    fn present(&self) -> bool;
    /// Gets the runtime installed (directly, or through an elevated copy) and returns the
    /// installer's exit code.
    fn install(&self) -> Result<i32, String>;
}

pub fn guidance(reason: &str) -> String {
    format!(
        "这台电脑缺少 Microsoft Edge WebView2 Runtime，自动安装没有成功：{reason}。这是系统组件缺失，不是 AgentCD 的问题。安装需要联网；请检查网络后重新打开 AgentCD，或从 Microsoft 官方页面手动安装：{DOWNLOAD_PAGE}"
    )
}

/// `Ok(true)` when the runtime was installed just now, `Ok(false)` when it was already there.
pub fn ensure(runtime: &dyn Runtime) -> Result<bool, String> {
    if runtime.present() {
        return Ok(false);
    }
    let code = runtime.install().map_err(|error| guidance(&error))?;
    crate::log_info!("webview2 installer finished with exit code {code}");
    if runtime.present() {
        return Ok(true);
    }
    Err(guidance(&format!(
        "安装程序已结束（退出码 {code}），但仍然检测不到 WebView2"
    )))
}

/// The system's Program Files folder from the Known Folder API, never from environment variables
/// (which any program running as the user could point at a folder it can write).
fn program_files() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };
    let path = unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let text = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        text?
    };
    let path = PathBuf::from(path);
    (path.is_absolute() && path.is_dir()).then_some(path)
}

/// A folder that did not exist before, directly under `<Program Files>\AgentCD`.
pub fn staging_dir(program_files: &Path) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or_default();
    program_files
        .join(PROGRAM_FOLDER)
        .join(format!(".webview2-setup-{}-{nonce}", std::process::id()))
}

fn is_link(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path)
        .map(|meta| {
            meta.file_type().is_symlink()
                || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        })
        .unwrap_or(false)
}

/// Creates `dir` (which must not exist yet; its parent may not be a link), writes the
/// bootstrapper and returns it opened read-only with only read sharing, so nothing can replace it
/// before it runs; the content is checked after the lock is taken.
pub fn stage(dir: &Path, bytes: &[u8]) -> Result<(PathBuf, File), String> {
    let parent = dir.parent().ok_or("安装程序的文件夹无效")?;
    if parent.exists() && is_link(parent) {
        return Err("安装程序的文件夹是一个链接，已停止".into());
    }
    fs::create_dir_all(parent).map_err(|error| format!("安装程序的文件夹建不起来：{error}"))?;
    fs::create_dir(dir).map_err(|error| format!("安装程序的临时文件夹建不起来：{error}"))?;
    let path = dir.join(FILE_NAME);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| format!("安装程序写不进临时文件夹：{error}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| format!("安装程序写不进临时文件夹：{error}"))?;
    drop(file);
    let mut locked = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|error| format!("安装程序文件打不开：{error}"))?;
    let mut written = Vec::with_capacity(bytes.len());
    locked
        .read_to_end(&mut written)
        .map_err(|error| format!("安装程序文件读不出来：{error}"))?;
    if written != bytes {
        return Err("安装程序文件在写入后被改动，已停止".into());
    }
    Ok((path, locked))
}

fn clean_up(dir: &Path, path: &Path, lock: File, created_parent: bool) {
    drop(lock);
    let _ = fs::remove_file(path);
    let _ = fs::remove_dir(dir);
    if created_parent {
        if let Some(parent) = dir.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
}

/// Runs the embedded bootstrapper. Must be called from an elevated process.
pub fn run_bootstrapper(program_files: &Path) -> Result<i32, String> {
    let dir = staging_dir(program_files);
    let created_parent = dir.parent().is_some_and(|parent| !parent.exists());
    let (path, lock) = stage(&dir, BOOTSTRAPPER)?;
    // Without /silent the bootstrapper shows Microsoft's own progress window.
    let mut child = match Command::new(&path)
        .arg("/install")
        .current_dir(&dir)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            clean_up(&dir, &path, lock, created_parent);
            return Err(format!("安装程序没能启动：{error}"));
        }
    };
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                clean_up(&dir, &path, lock, created_parent);
                return Err(error.to_string());
            }
        }
        if started.elapsed() >= TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            clean_up(&dir, &path, lock, created_parent);
            return Err(format!(
                "安装超过 {} 分钟没有完成，已停止",
                TIMEOUT.as_secs() / 60
            ));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    clean_up(&dir, &path, lock, created_parent);
    Ok(status.code().unwrap_or(-1))
}

fn elevated() -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

/// Starts this exe elevated with `--install-webview2` and waits for it.
fn run_elevated_copy() -> Result<i32, String> {
    use windows::{
        core::{HSTRING, PCWSTR},
        Win32::{
            Foundation::{CloseHandle, ERROR_CANCELLED},
            System::Threading::{GetExitCodeProcess, WaitForSingleObject},
            UI::{
                Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW},
                WindowsAndMessaging::SW_SHOWNORMAL,
            },
        },
    };
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let file = HSTRING::from(exe.as_os_str());
    let verb = HSTRING::from("runas");
    let parameters = HSTRING::from(INSTALL_FLAG);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        if let Err(error) = ShellExecuteExW(&mut info) {
            if error.code() == ERROR_CANCELLED.to_hresult() {
                return Err("没有获得管理员权限（用户账户控制被取消）".into());
            }
            return Err(format!("没能以管理员身份启动安装：{error}"));
        }
        if info.hProcess.is_invalid() {
            return Err("没能以管理员身份启动安装".into());
        }
        WaitForSingleObject(
            info.hProcess,
            (TIMEOUT.as_millis() as u32).saturating_add(60_000),
        );
        let mut code = 0u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        Ok(code as i32)
    }
}

pub struct NativeRuntime;

impl Runtime for NativeRuntime {
    fn present(&self) -> bool {
        tauri::webview_version().is_ok()
    }
    fn install(&self) -> Result<i32, String> {
        if elevated() {
            let base = program_files().ok_or("找不到 Program Files 文件夹")?;
            run_bootstrapper(&base)
        } else {
            run_elevated_copy()
        }
    }
}

pub fn message_box(text: &str) {
    use windows::{
        core::{HSTRING, PCWSTR},
        Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK},
    };
    let text = HSTRING::from(text);
    let title = HSTRING::from("AgentCD");
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_OK | MB_ICONWARNING,
        );
    }
}

/// The elevated helper mode. Returns an exit code when the process was started for it.
pub fn run_if_requested(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(INSTALL_FLAG) {
        return None;
    }
    if !elevated() {
        return Some(2);
    }
    let Some(base) = program_files() else {
        return Some(3);
    };
    Some(match run_bootstrapper(&base) {
        Ok(code) => code,
        Err(error) => {
            crate::log_warn!("webview2 install failed: {error}");
            4
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct Fake {
        present: RefCell<Vec<bool>>,
        result: Result<i32, String>,
        installs: Cell<u32>,
    }

    impl Fake {
        fn new(present: &[bool], result: Result<i32, String>) -> Self {
            Self {
                present: RefCell::new(present.to_vec()),
                result,
                installs: Cell::new(0),
            }
        }
    }

    impl Runtime for Fake {
        fn present(&self) -> bool {
            let mut answers = self.present.borrow_mut();
            if answers.len() > 1 {
                answers.remove(0)
            } else {
                answers[0]
            }
        }
        fn install(&self) -> Result<i32, String> {
            self.installs.set(self.installs.get() + 1);
            self.result.clone()
        }
    }

    fn temp() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn an_installed_runtime_runs_nothing() {
        let fake = Fake::new(&[true], Ok(0));
        assert_eq!(ensure(&fake), Ok(false));
        assert_eq!(fake.installs.get(), 0);
    }

    #[test]
    fn a_missing_runtime_is_installed_once_and_then_found() {
        let fake = Fake::new(&[false, true], Ok(0));
        assert_eq!(ensure(&fake), Ok(true));
        assert_eq!(fake.installs.get(), 1);
    }

    #[test]
    fn a_failed_install_explains_and_links_the_manual_download() {
        let fake = Fake::new(&[false], Err("网络不通".into()));
        let error = ensure(&fake).unwrap_err();
        assert!(
            error.contains("网络不通")
                && error.contains(DOWNLOAD_PAGE)
                && error.contains("不是 AgentCD 的问题"),
            "{error}"
        );
        let fake = Fake::new(&[false], Ok(1602));
        let error = ensure(&fake).unwrap_err();
        assert!(
            error.contains("退出码 1602") && error.contains("仍然检测不到"),
            "{error}"
        );
    }

    #[test]
    fn the_embedded_bootstrapper_is_the_signed_microsoft_file() {
        assert_eq!(BOOTSTRAPPER.len(), 1_889_488);
        assert_eq!(&BOOTSTRAPPER[..2], b"MZ");
    }

    #[test]
    fn staging_needs_a_new_folder_and_locks_the_result_against_writes() {
        let dir = temp();
        let planted = dir.path().join("planted");
        fs::create_dir(&planted).unwrap();
        fs::write(planted.join("version.dll"), b"planted").unwrap();
        assert!(
            stage(&planted, b"payload").is_err(),
            "an existing folder is never used"
        );
        let fresh = dir.path().join("fresh");
        let (path, lock) = stage(&fresh, b"payload").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"payload");
        assert_eq!(fs::read_dir(&fresh).unwrap().count(), 1);
        assert!(
            OpenOptions::new().write(true).open(&path).is_err(),
            "nothing may write it while staged"
        );
        assert!(
            fs::remove_file(&path).is_err(),
            "nothing may delete or swap it while staged"
        );
        clean_up(&fresh, &path, lock, false);
        assert!(!fresh.exists());
    }

    #[test]
    fn the_staging_folder_is_new_each_time_and_under_the_program_folder() {
        let a = staging_dir(Path::new(r"C:\Program Files"));
        std::thread::sleep(Duration::from_millis(2));
        let b = staging_dir(Path::new(r"C:\Program Files"));
        assert_ne!(a, b);
        assert_eq!(a.parent().unwrap(), Path::new(r"C:\Program Files\AgentCD"));
        assert!(a
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".webview2-setup-"));
    }

    #[test]
    fn program_files_comes_from_the_system_not_the_environment() {
        let real = program_files().expect("Program Files");
        std::env::set_var("ProgramW6432", r"X:\planted");
        std::env::set_var("ProgramFiles", r"X:\planted");
        assert_eq!(program_files(), Some(real.clone()));
        assert!(real
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with("program files"));
    }

    #[test]
    fn helper_mode_only_runs_for_its_flag() {
        assert_eq!(run_if_requested(&["agentcd".into()]), None);
        assert_eq!(
            run_if_requested(&["agentcd".into(), "--autostart".into()]),
            None
        );
    }
}
