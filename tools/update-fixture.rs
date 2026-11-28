// Stand-in for a new AgentCD.exe in the updater's handoff tests. Built twice by
// tools/test-update.mjs: `--cfg fixture_ready` answers the handoff, `--cfg fixture_crash` exits
// without signalling. The protocol is the one in src-tauri/src/app/updater/transaction.rs.
use std::{ffi::c_void, fs, path::PathBuf};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> *mut c_void;
    fn SetEvent(event: *mut c_void) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        path: *mut u16,
        size: *mut u32,
    ) -> i32;
}
const EVENT_MODIFY_STATE: u32 = 0x0002;
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.iter().any(|a| a == "--update-failed") {
        return;
    }
    if let Some(at) = args.iter().position(|a| a == "--after-update") {
        if cfg!(fixture_crash) {
            std::process::exit(23);
        }
        let pid = &args[at + 1];
        let name: Vec<u16> = format!("Local\\AgentCD.UpdateReady.{pid}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
            if event.is_null() {
                std::process::exit(24);
            }
            SetEvent(event);
            CloseHandle(event);
        }
        std::thread::sleep(std::time::Duration::from_millis(1500));
        return;
    }
    if args.iter().any(|a| a == "--hold") {
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    if let Some(at) = args.iter().position(|a| a == "--rename-self") {
        let original = std::env::current_exe().unwrap();
        let stem = original.file_stem().unwrap().to_string_lossy().into_owned();
        let old = original.with_file_name(format!("{stem}.old.exe"));
        fs::rename(&original, &old).unwrap();
        let query = PathBuf::from(&args[at + 1]);
        let mut buffer = vec![0u16; 32768];
        let mut size = buffer.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(GetCurrentProcess(), 0, buffer.as_mut_ptr(), &mut size);
        }
        fs::write(query, String::from_utf16(&buffer[..size as usize]).unwrap()).unwrap();
    }
}
