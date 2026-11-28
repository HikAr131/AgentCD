//! A small rotating text log in `<data>/logs`. Lines never carry account ids, e-mail addresses,
//! tokens or file contents: callers log codes and counts only.
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const FILE: &str = "agentcd.log";
const MAX_BYTES: u64 = 1024 * 1024;
const KEEP: usize = 3;

struct Sink {
    dir: PathBuf,
    file: Option<File>,
    written: u64,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

pub fn init(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    let path = dir.join(FILE);
    let written = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok();
    let _ = SINK.set(Mutex::new(Sink {
        dir: dir.to_path_buf(),
        file,
        written,
    }));
}

fn rotate(sink: &mut Sink) {
    sink.file = None;
    for index in (1..KEEP).rev() {
        let from = sink.dir.join(format!("agentcd.{index}.log"));
        let to = sink.dir.join(format!("agentcd.{}.log", index + 1));
        let _ = fs::rename(from, to);
    }
    let _ = fs::rename(sink.dir.join(FILE), sink.dir.join("agentcd.1.log"));
    let _ = fs::remove_file(sink.dir.join(format!("agentcd.{}.log", KEEP + 1)));
    sink.file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(sink.dir.join(FILE))
        .ok();
    sink.written = 0;
}

pub fn write(level: &str, message: &str) {
    let line = format!(
        "{} {level} {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        message.replace(['\r', '\n'], " ")
    );
    #[cfg(debug_assertions)]
    eprint!("{line}");
    let Some(sink) = SINK.get() else { return };
    let Ok(mut sink) = sink.lock() else { return };
    if sink.written + line.len() as u64 > MAX_BYTES {
        rotate(&mut sink);
    }
    if let Some(file) = sink.file.as_mut() {
        if file.write_all(line.as_bytes()).is_ok() {
            sink.written += line.len() as u64;
        }
    }
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::iter::once(dir.join(FILE))
        .chain((1..=KEEP).map(|index| dir.join(format!("agentcd.{index}.log"))))
        .filter(|path| path.is_file())
        .collect();
    files.dedup();
    files
}

#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => { $crate::app::logging::write("INFO", &format!($($arg)*)) };
}

#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => { $crate::app::logging::write("WARN", &format!($($arg)*)) };
}
