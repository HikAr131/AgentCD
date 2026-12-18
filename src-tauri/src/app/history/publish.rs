//! Publish a fully initialized SQLite file without replacing an existing database.
use std::{
    fs,
    hash::{BuildHasher, RandomState},
    io,
    path::{Path, PathBuf},
};

pub(super) struct Staged {
    path: PathBuf,
    installed: bool,
}

impl Staged {
    pub fn create(dir: &Path) -> io::Result<Self> {
        let nonce = RandomState::new().hash_one(std::process::id());
        let path = dir.join(format!(".history-{nonce:016x}.tmp"));
        fs::File::create_new(&path)?;
        Ok(Self {
            path,
            installed: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn publish(mut self, destination: &Path) -> io::Result<()> {
        move_exclusive(&self.path, destination)?;
        self.installed = true;
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if !self.installed || !cfg!(any(windows, target_os = "macos")) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
fn move_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH},
    };
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (from, to) = (wide(from), wide(to));
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|_| io::Error::last_os_error())
}

#[cfg(target_os = "macos")]
fn move_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    use std::{
        ffi::{c_char, c_int, c_uint, CString},
        os::unix::ffi::OsStrExt,
    };
    const RENAME_EXCL: c_uint = 4;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn move_exclusive(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)
}

#[test]
fn existing_destination_cannot_be_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let staged = Staged::create(dir.path()).unwrap();
    let final_path = dir.path().join("history.sqlite3");
    fs::write(&final_path, b"keep").unwrap();
    assert!(staged.publish(&final_path).is_err());
    assert_eq!(fs::read(final_path).unwrap(), b"keep");
}
