//! Use only a local pack's fixed-size still. Neither its path nor its metadata leaves Rust.
use serde::Deserialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    Claude,
    Gpt,
    Gemini,
}

impl Vendor {
    fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Gpt => "gpt",
            Self::Gemini => "gemini",
        }
    }
}

pub(super) fn data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    return Some(agentcd_core::paths::home_dir()?.join("Library/Application Support"));
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}

pub(super) fn metadata(path: &Path) -> Option<fs::Metadata> {
    let meta = path.symlink_metadata().ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    (!meta.is_symlink()).then_some(meta)
}

fn read(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = metadata(path)?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

#[derive(Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    id: String,
    preview: String,
}

fn preview(root: &Path, vendor: Vendor) -> Option<Vec<u8>> {
    if !root.is_absolute() {
        return None;
    }
    let mut dir = root.to_path_buf();
    for part in ["AgentSpeed", "Characters", vendor.id()] {
        dir.push(part);
        if !metadata(&dir)?.is_dir() {
            return None;
        }
    }
    let manifest: Manifest =
        serde_json::from_slice(&read(&dir.join("manifest.json"), 64 * 1024)?).ok()?;
    if manifest.format != "agent-speed-character-pack"
        || manifest.version != 1
        || manifest.id != vendor.id()
        || manifest.preview != "preview.png"
    {
        return None;
    }
    let png = read(&dir.join("preview.png"), 2 * 1024 * 1024)?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
        || png.get(16..20)? != 512u32.to_be_bytes()
        || png.get(20..24)? != 640u32.to_be_bytes()
    {
        return None;
    }
    let image = tauri::image::Image::from_bytes(&png).ok()?;
    (image.width() == 512 && image.height() == 640).then(|| image.rgba().to_vec())
}

pub fn pixels(vendor: Vendor) -> Vec<u8> {
    data_dir()
        .and_then(|root| preview(&root, vendor))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_invalid_or_redirected_pack_is_unavailable() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(preview(tmp.path(), Vendor::Claude).is_none());
        let dir = tmp.path().join("AgentSpeed/Characters/claude");
        fs::create_dir_all(&dir).unwrap();
        for (id, name) in [
            ("gpt", "preview.png"),
            ("claude", "../other.png"),
            ("claude", "preview.png"),
        ] {
            let json = serde_json::json!({"id":id, "format":"agent-speed-character-pack", "version":1, "preview":name});
            fs::write(dir.join("manifest.json"), json.to_string()).unwrap();
            fs::write(dir.join("preview.png"), b"invalid").unwrap();
            assert!(preview(tmp.path(), Vendor::Claude).is_none());
        }
        assert!(serde_json::from_str::<Vendor>("\"../other\"").is_err());
    }

    #[test]
    #[ignore = "Only for a machine with all three Agent Speed packs installed"]
    fn installed_packs() {
        for vendor in [Vendor::Claude, Vendor::Gpt, Vendor::Gemini] {
            assert_eq!(pixels(vendor).len(), 512 * 640 * 4, "{}", vendor.id());
        }
    }
}
