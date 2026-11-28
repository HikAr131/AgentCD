//! System notifications. Windows: a balloon from a hidden notification-area icon, which Windows 10
//! and 11 show as a toast attributed to this exe (works for a portable exe with no registered app
//! id). macOS: the notification plugin.
use tauri::AppHandle;

#[cfg(windows)]
pub fn show(app: &AppHandle, title: &str, body: &str) -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    use tauri::Manager;
    use windows::Win32::{
        Foundation::HWND,
        UI::Shell::{
            Shell_NotifyIconW, NIF_INFO, NIF_STATE, NIIF_INFO, NIM_ADD, NIM_DELETE, NIS_HIDDEN,
            NOTIFYICONDATAW,
        },
    };
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    const ICON_ID: u32 = 0x4143;

    let Some(window) = app.get_webview_window(crate::app::windows::PANEL) else {
        return false;
    };
    let Ok(raw) = window.hwnd() else { return false };
    let hwnd = HWND(raw.0 as _);
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_INFO | NIF_STATE,
        dwState: NIS_HIDDEN,
        dwStateMask: NIS_HIDDEN,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    let fill = |slot: &mut [u16], text: &str| {
        let limit = slot.len() - 1;
        for (target, unit) in slot.iter_mut().zip(text.encode_utf16().take(limit)) {
            *target = unit;
        }
    };
    fill(&mut data.szInfoTitle, title);
    fill(&mut data.szInfo, body);
    let remove = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    };
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &remove);
    }
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        return false;
    }
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let handle = hwnd.0 as usize;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        if GENERATION.load(Ordering::Acquire) == generation {
            let remove = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: HWND(handle as _),
                uID: ICON_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &remove);
            }
        }
    });
    true
}

#[cfg(target_os = "macos")]
pub fn show(app: &AppHandle, title: &str, body: &str) -> bool {
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .is_ok()
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn show(_app: &AppHandle, _title: &str, _body: &str) -> bool {
    false
}
