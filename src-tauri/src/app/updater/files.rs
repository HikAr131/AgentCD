//! Windows: file operations of the update that refuse links, reparse points and existing targets.
use super::UpdateError;
use sha2::{Digest, Sha256};
use std::os::windows::{
    ffi::OsStrExt,
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{
        GetFileInformationByHandle, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
        MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    },
};

const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_SHARE_READ: u32 = 1;

pub fn failure() -> UpdateError {
    UpdateError::Replace
}

pub fn safe_entry(path: &Path, directory: bool) -> Result<(), UpdateError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| failure())?;
    if metadata.file_attributes() & REPARSE_POINT != 0
        || metadata.file_type().is_symlink()
        || metadata.is_dir() != directory
    {
        return Err(failure());
    }
    if !directory {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(path)
            .map_err(|_| failure())?;
        single_link(&file)?;
    }
    Ok(())
}

pub fn single_link(file: &File) -> Result<(), UpdateError> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
        .map_err(|_| failure())?;
    if info.nNumberOfLinks != 1 || info.dwFileAttributes & REPARSE_POINT != 0 {
        return Err(failure());
    }
    Ok(())
}

pub fn ancestors(path: &Path) -> Result<(), UpdateError> {
    if !path.is_absolute() {
        return Err(failure());
    }
    for ancestor in path.ancestors() {
        if !ancestor.as_os_str().is_empty() {
            safe_entry(ancestor, true)?;
        }
    }
    Ok(())
}

pub fn updates(root: &Path) -> Result<PathBuf, UpdateError> {
    ancestors(root)?;
    let updates = root.join("updates");
    if !updates.exists() {
        fs::create_dir(&updates).map_err(|_| failure())?;
    }
    ancestors(&updates)?;
    Ok(updates)
}

pub fn create(path: &Path) -> Result<File, UpdateError> {
    ancestors(path.parent().ok_or_else(failure)?)?;
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| failure())?;
    single_link(&file)?;
    Ok(file)
}

pub fn verify(path: &Path, size: u64, hash: &str) -> Result<(), UpdateError> {
    safe_entry(path, false)?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| failure())?;
    single_link(&file)?;
    check_contents(&mut file, size, hash)
}

/// Opens `path` so that nobody can write, rename or delete it while the returned handle lives,
/// then checks its size and SHA-256 through that same handle. Whatever starts from `path` while
/// the handle is held runs exactly these bytes.
pub fn pin_verified(path: &Path, size: u64, hash: &str) -> Result<File, UpdateError> {
    ancestors(path.parent().ok_or_else(failure)?)?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| failure())?;
    single_link(&file)?;
    check_contents(&mut file, size, hash)?;
    Ok(file)
}

fn check_contents(file: &mut File, size: u64, hash: &str) -> Result<(), UpdateError> {
    if file.metadata().map_err(|_| failure())?.len() != size {
        return Err(UpdateError::Verify);
    }
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 32 * 1024];
    let mut read_total = 0;
    loop {
        let n = file.read(&mut buffer).map_err(|_| failure())?;
        if n == 0 {
            break;
        }
        read_total += n as u64;
        if read_total > size {
            return Err(UpdateError::Verify);
        }
        digest.update(&buffer[..n]);
    }
    let actual = format!("{:x}", digest.finalize());
    if !actual.eq_ignore_ascii_case(hash) {
        return Err(UpdateError::Verify);
    }
    Ok(())
}

pub fn copy_verified(from: &Path, to: &Path, size: u64, hash: &str) -> Result<(), UpdateError> {
    verify(from, size, hash)?;
    let source = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(from)
        .map_err(|_| failure())?;
    single_link(&source)?;
    let mut destination = create(to)?;
    let copied =
        std::io::copy(&mut source.take(size + 1), &mut destination).map_err(|_| failure())?;
    if copied != size {
        return Err(UpdateError::Verify);
    }
    destination
        .flush()
        .and_then(|_| destination.sync_all())
        .map_err(|_| failure())?;
    drop(destination);
    verify(to, size, hash)
}

pub fn remove(path: &Path) -> Result<(), UpdateError> {
    if !path.exists() {
        return Ok(());
    }
    ancestors(path.parent().ok_or_else(failure)?)?;
    safe_entry(path, false)?;
    retry(|| fs::remove_file(path))
}

/// Deletes the previous version's file, or schedules it for the next restart while it is busy.
pub fn cleanup_old(path: &Path) {
    if remove(path).is_ok() || !path.exists() {
        return;
    }
    if ancestors(path.parent().unwrap_or(Path::new(""))).is_err()
        || safe_entry(path, false).is_err()
    {
        return;
    }
    let source: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let _ = MoveFileExW(
            windows::core::PCWSTR(source.as_ptr()),
            windows::core::PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        );
    }
}

pub fn rename(from: &Path, to: &Path) -> Result<(), UpdateError> {
    ancestors(from.parent().ok_or_else(failure)?)?;
    ancestors(to.parent().ok_or_else(failure)?)?;
    safe_entry(from, false)?;
    if to.try_exists().map_err(|_| failure())? {
        return Err(failure());
    }
    let source: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    retry(|| {
        unsafe {
            MoveFileExW(
                windows::core::PCWSTR(source.as_ptr()),
                windows::core::PCWSTR(destination.as_ptr()),
                MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|_| std::io::Error::last_os_error())
    })
}

/// Moves `from` onto `to` in one step, replacing `to` if it exists, so there is never a moment
/// without a file at `to`. When the move fails both files stay where they were.
pub fn replace(from: &Path, to: &Path) -> Result<(), UpdateError> {
    ancestors(from.parent().ok_or_else(failure)?)?;
    ancestors(to.parent().ok_or_else(failure)?)?;
    safe_entry(from, false)?;
    match fs::symlink_metadata(to) {
        Ok(metadata)
            if metadata.is_dir()
                || metadata.file_type().is_symlink()
                || metadata.file_attributes() & REPARSE_POINT != 0 =>
        {
            return Err(failure())
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(failure()),
    }
    let source: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    retry(|| {
        unsafe {
            MoveFileExW(
                windows::core::PCWSTR(source.as_ptr()),
                windows::core::PCWSTR(destination.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|_| std::io::Error::last_os_error())
    })
}

/// Retries sharing violations and access denials for about two seconds.
fn retry(mut operation: impl FnMut() -> std::io::Result<()>) -> Result<(), UpdateError> {
    for delay in [0, 40, 100, 250, 500, 1000] {
        if delay > 0 {
            std::thread::sleep(Duration::from_millis(delay));
        }
        match operation() {
            Ok(()) => return Ok(()),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => (),
            Err(_) => return Err(failure()),
        }
    }
    Err(failure())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_hardlinks_before_any_write() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.exe");
        let linked = dir.path().join("linked.exe");
        fs::write(&source, b"untouched").unwrap();
        fs::hard_link(&source, &linked).unwrap();
        assert!(safe_entry(&linked, false).is_err());
        assert!(remove(&linked).is_err());
        assert_eq!(fs::read(&source).unwrap(), b"untouched");
    }

    #[test]
    fn copy_checks_hash_and_cannot_overwrite_existing_destination() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("package.exe");
        let destination = dir.path().join("AgentCD.new.exe");
        fs::write(&source, b"package").unwrap();
        let hash = format!("{:x}", Sha256::digest(b"package"));
        assert_eq!(
            copy_verified(&source, &destination, 7, &"0".repeat(64)).unwrap_err(),
            UpdateError::Verify
        );
        assert_eq!(
            copy_verified(&source, &destination, 8, &hash).unwrap_err(),
            UpdateError::Verify
        );
        assert!(!destination.exists());
        copy_verified(&source, &destination, 7, &hash).unwrap();
        assert!(copy_verified(&source, &destination, 7, &hash).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"package");
    }

    #[test]
    fn a_pinned_file_is_checked_through_its_handle_and_cannot_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("AgentCD.exe");
        fs::write(&path, b"verified").unwrap();
        let hash = format!("{:x}", Sha256::digest(b"verified"));
        let pinned = pin_verified(&path, 8, &hash).unwrap();
        assert!(
            fs::write(&path, b"swapped!").is_err(),
            "no writer while pinned"
        );
        assert!(fs::remove_file(&path).is_err(), "no delete while pinned");
        assert!(
            fs::rename(&path, dir.path().join("moved.exe")).is_err(),
            "no rename while pinned"
        );
        assert!(fs::read(&path).is_ok(), "readers are still welcome");
        drop(pinned);
        fs::write(&path, b"swapped!").unwrap();
        assert_eq!(
            pin_verified(&path, 8, &hash).unwrap_err(),
            UpdateError::Verify
        );
        assert_eq!(
            pin_verified(&path, 9, &hash).unwrap_err(),
            UpdateError::Verify
        );
    }

    #[test]
    fn replace_moves_over_the_target_in_one_step() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("AgentCD.old.exe");
        let to = dir.path().join("AgentCD.exe");
        fs::write(&from, b"old").unwrap();
        fs::write(&to, b"new").unwrap();
        replace(&from, &to).unwrap();
        assert_eq!(fs::read(&to).unwrap(), b"old");
        assert!(!from.exists());
        // A target held open without delete sharing cannot be replaced: both files stay.
        fs::write(&from, b"older").unwrap();
        let held = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&to)
            .unwrap();
        assert_eq!(replace(&from, &to).unwrap_err(), UpdateError::Replace);
        drop(held);
        assert_eq!(fs::read(&to).unwrap(), b"old");
        assert_eq!(fs::read(&from).unwrap(), b"older");
        let folder = dir.path().join("folder");
        fs::create_dir(&folder).unwrap();
        assert!(replace(&from, &folder).is_err());
        assert!(from.exists());
    }
}
