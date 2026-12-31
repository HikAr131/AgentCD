//! System actions for a validated PNG.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;
use tauri::WebviewWindow;

#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod win;

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Copy,
    Save,
    Share,
}

fn decode(data: &str) -> Option<Vec<u8>> {
    if data.len() > 10 * 1024 * 1024 {
        return None;
    }
    let png = STANDARD.decode(data).ok()?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
        || png.get(16..20)? != 1080u32.to_be_bytes()
        || png.get(20..24)? != 1350u32.to_be_bytes()
    {
        return None;
    }
    tauri::image::Image::from_bytes(&png).ok()?;
    Some(png)
}

pub fn run(
    window: &WebviewWindow,
    action: Action,
    name: String,
    data: String,
) -> Result<bool, String> {
    if !name.starts_with("AgentCD-")
        || name.len() > 64
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("invalidName".into());
    }
    let png = decode(&data).ok_or("invalidImage")?;
    #[cfg(windows)]
    return win::run(window, action, &format!("{name}.png"), png)
        .map_err(|_| "exportFailed".into());
    #[cfg(target_os = "macos")]
    return mac::run(window, action, &format!("{name}.png"), png)
        .map_err(|_| "exportFailed".into());
    #[cfg(not(any(windows, target_os = "macos")))]
    Err("unsupported".into())
}
