//! The diagnostic package: one zip on the desktop with the user's note, a summary of the app's
//! state (percentages, reset times, error codes — no ids, no paths of the user's files) and the
//! app's own logs.
use crate::app::logging;
use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

pub const MAX_NOTE_CHARS: usize = 2000;

pub fn clean_note(note: &str) -> String {
    note.replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .take(MAX_NOTE_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

pub struct Saved {
    pub path: PathBuf,
    pub file_name: String,
}

pub fn file_name(now: chrono::DateTime<chrono::Local>) -> String {
    format!("AgentCD-diagnostics-{}.zip", now.format("%Y%m%d-%H%M%S"))
}

pub fn build(note: &str, summary: &Value, logs_dir: &Path) -> std::io::Result<Vec<u8>> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let note = clean_note(note);
    if !note.is_empty() {
        zip.start_file("note.txt", options)
            .map_err(std::io::Error::other)?;
        zip.write_all(note.as_bytes())?;
        zip.write_all(b"\n")?;
    }
    zip.start_file("summary.json", options)
        .map_err(std::io::Error::other)?;
    zip.write_all(&serde_json::to_vec_pretty(summary).map_err(std::io::Error::other)?)?;
    for log in logging::files(logs_dir) {
        let Some(name) = log.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Ok(bytes) = fs::read(&log) else { continue };
        zip.start_file(format!("logs/{name}"), options)
            .map_err(std::io::Error::other)?;
        zip.write_all(&bytes)?;
    }
    Ok(zip.finish().map_err(std::io::Error::other)?.into_inner())
}

pub fn save(folder: &Path, bytes: &[u8]) -> std::io::Result<Saved> {
    fs::create_dir_all(folder)?;
    let base = file_name(chrono::Local::now());
    let stem = base.trim_end_matches(".zip").to_string();
    for counter in 1..100 {
        let name = if counter == 1 {
            base.clone()
        } else {
            format!("{stem}-{counter}.zip")
        };
        let path = folder.join(&name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(Saved {
                    path,
                    file_name: name,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::other(
        "too many diagnostic packages with the same name",
    ))
}

/// Opens the file manager with the file selected.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut argument = std::ffi::OsString::from("/select,\"");
        argument.push(path.as_os_str());
        argument.push("\"");
        std::process::Command::new("explorer.exe")
            .raw_arg(argument)
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(parent) = path.parent() {
        open::that_detached(parent)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Read;

    #[test]
    fn note_is_cleaned_and_capped() {
        assert_eq!(clean_note("  hi\u{0}\r\nthere \u{7}"), "hi\nthere");
        assert_eq!(
            clean_note(&"字".repeat(3000)).chars().count(),
            MAX_NOTE_CHARS
        );
    }

    #[test]
    fn package_holds_note_summary_and_logs() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("agentcd.log"), "line\n").unwrap();
        let bytes = build("面板空白", &json!({"version":"0.0.1"}), &logs).unwrap();
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut names: Vec<_> = archive.file_names().map(str::to_string).collect();
        names.sort();
        assert_eq!(names, ["logs/agentcd.log", "note.txt", "summary.json"]);
        let mut note = String::new();
        archive
            .by_name("note.txt")
            .unwrap()
            .read_to_string(&mut note)
            .unwrap();
        assert_eq!(note, "面板空白\n");
    }

    #[test]
    fn saving_twice_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let first = save(dir.path(), b"a").unwrap();
        let second = save(dir.path(), b"b").unwrap();
        assert_ne!(first.path, second.path);
        assert_eq!(fs::read(first.path).unwrap(), b"a");
    }
}
