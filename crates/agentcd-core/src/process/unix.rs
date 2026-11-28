use std::path::PathBuf;

use super::ProcessInfo;

pub(super) fn is_alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, OsStr};
    use std::mem::{size_of, zeroed};
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;

    use super::ProcessInfo;

    pub(super) fn exe_path(pid: u32) -> Option<PathBuf> {
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the buffer size is passed in; the result is the number of bytes written.
        let len = unsafe {
            libc::proc_pidpath(
                pid as libc::c_int,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
            )
        };
        if len <= 0 {
            return None;
        }
        Some(PathBuf::from(OsStr::from_bytes(&buf[..len as usize])))
    }

    fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
        // SAFETY: proc_pidinfo fills at most `size` bytes of a zeroed proc_bsdinfo.
        unsafe {
            let mut info: libc::proc_bsdinfo = zeroed();
            let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
            let n = libc::proc_pidinfo(
                pid as libc::c_int,
                libc::PROC_PIDTBSDINFO,
                0,
                (&mut info as *mut libc::proc_bsdinfo).cast(),
                size,
            );
            (n == size).then_some(info)
        }
    }

    pub(super) fn list() -> Vec<ProcessInfo> {
        // SAFETY: a null buffer asks for the count; the second call fills at most `bytes`.
        let pids = unsafe {
            let count = libc::proc_listallpids(std::ptr::null_mut(), 0);
            if count <= 0 {
                return Vec::new();
            }
            let mut pids = vec![0 as libc::pid_t; count as usize + 64];
            let bytes = (pids.len() * size_of::<libc::pid_t>()) as libc::c_int;
            let n = libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes);
            if n <= 0 {
                return Vec::new();
            }
            pids.truncate((n as usize).min(pids.len()));
            pids
        };
        let mut out = Vec::new();
        for pid in pids.into_iter().filter(|p| *p > 0) {
            let pid = pid as u32;
            let info = bsd_info(pid);
            let path = exe_path(pid);
            let name = match (&path, &info) {
                (Some(p), _) => p.file_name().map(|n| n.to_string_lossy().into_owned()),
                (None, Some(i)) => {
                    let bytes: Vec<u8> = i
                        .pbi_name
                        .iter()
                        .map(|c| *c as u8)
                        .chain(std::iter::once(0))
                        .collect();
                    CStr::from_bytes_until_nul(&bytes)
                        .ok()
                        .map(|c| c.to_string_lossy().into_owned())
                }
                (None, None) => None,
            };
            let Some(name) = name else {
                continue;
            };
            out.push(ProcessInfo {
                pid,
                parent_pid: info.map(|i| i.pbi_ppid).unwrap_or(0),
                name,
                path,
            });
        }
        out
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::fs;
    use std::path::PathBuf;

    use super::ProcessInfo;

    pub(super) fn exe_path(pid: u32) -> Option<PathBuf> {
        fs::read_link(format!("/proc/{pid}/exe")).ok()
    }

    fn parent_pid(pid: u32) -> u32 {
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return 0;
        };
        let Some(after) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
            return 0;
        };
        after
            .split_whitespace()
            .nth(1)
            .and_then(|p| p.parse().ok())
            .unwrap_or(0)
    }

    pub(super) fn list() -> Vec<ProcessInfo> {
        let Ok(entries) = fs::read_dir("/proc") else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let path = exe_path(pid);
            let name = match &path {
                Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()),
                None => fs::read_to_string(format!("/proc/{pid}/comm"))
                    .ok()
                    .map(|c| c.trim().to_owned()),
            };
            let Some(name) = name else {
                continue;
            };
            out.push(ProcessInfo {
                pid,
                parent_pid: parent_pid(pid),
                name,
                path,
            });
        }
        out
    }
}

pub(super) fn list() -> Vec<ProcessInfo> {
    imp::list()
}

pub(super) fn exe_path(pid: u32) -> Option<PathBuf> {
    imp::exe_path(pid)
}
