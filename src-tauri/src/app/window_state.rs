//! Layout state is independent from preferences. Window positions are physical pixels.
use agentcd_core::placement::Orb;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, sync::Mutex};

const FILE: &str = "window-state.json";
const LAYOUT_VERSION: u32 = 2;
static WRITE: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Main {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub orb: Option<Orb>,
    pub main: Option<Main>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    layout_version: u32,
    #[serde(flatten)]
    windows: WindowState,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LayoutVersion {
    layout_version: u32,
}

#[derive(Deserialize)]
struct Legacy {
    orb: Option<LegacyPosition>,
}

#[derive(Deserialize)]
struct LegacyPosition {
    x: f64,
    y: f64,
}

fn read(data: &Path) -> std::io::Result<WindowState> {
    let bytes = match fs::read(data.join(FILE)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(WindowState::default()),
        Err(err) => return Err(err),
    };
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes);
    let version: LayoutVersion = serde_json::from_slice(bytes).map_err(std::io::Error::other)?;
    let mut saved = match version.layout_version {
        1 => {
            let legacy: Legacy = serde_json::from_slice(bytes).map_err(std::io::Error::other)?;
            WindowState {
                orb: legacy.orb.map(|p| Orb::free((p.x, p.y))),
                main: None,
            }
        }
        LAYOUT_VERSION => {
            serde_json::from_slice::<Stored>(bytes)
                .map_err(std::io::Error::other)?
                .windows
        }
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Unsupported layout",
            ))
        }
    };
    let coordinate = |v: f64| (i32::MIN as f64..=i32::MAX as f64).contains(&v);
    saved.orb = saved
        .orb
        .filter(|orb| coordinate(orb.x) && coordinate(orb.y))
        .map(|mut orb| {
            orb.dock = orb.dock.filter(|dock| (0.0..=1.0).contains(&dock.ratio));
            orb
        });
    saved.main = saved.main.filter(|m| {
        coordinate(m.x)
            && coordinate(m.y)
            && m.width >= super::windows::SETTINGS_MIN.0
            && m.height >= super::windows::SETTINGS_MIN.1
    });
    Ok(saved)
}

pub fn load(data: &Path) -> WindowState {
    read(data).unwrap_or_default()
}

pub fn update(data: &Path, edit: impl FnOnce(&mut WindowState)) -> std::io::Result<()> {
    let _guard = super::state::lock(&WRITE);
    let mut windows = read(data)?;
    let previous = windows.clone();
    edit(&mut windows);
    if windows == previous {
        return Ok(());
    }
    let stored = Stored {
        layout_version: LAYOUT_VERSION,
        windows,
    };
    fs::create_dir_all(data)?;
    let temp = data.join("window-state.json.tmp");
    fs::write(
        &temp,
        serde_json::to_vec(&stored).map_err(std::io::Error::other)?,
    )?;
    fs::rename(temp, data.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_version_gate() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), WindowState::default());
        fs::write(
            dir.path().join(FILE),
            br#"{"layoutVersion":1,"orb":{"x":12,"y":34},"main":{"obsolete":true}}"#,
        )
        .unwrap();
        let orb = Some(Orb::free((12., 34.)));
        assert_eq!(load(dir.path()), WindowState { orb, main: None });
        let main = Some(Main {
            x: -1300.,
            y: 40.,
            width: 1100.,
            height: 750.,
        });
        update(dir.path(), |s| s.main = main).unwrap();
        assert_eq!(load(dir.path()), WindowState { orb, main });
        let docked = Some(Orb {
            x: -1920.,
            y: 50.,
            dock: Some(agentcd_core::placement::Dock {
                edge: agentcd_core::placement::Edge::Left,
                ratio: 0.37,
            }),
        });
        update(dir.path(), |s| s.orb = docked).unwrap();
        assert_eq!(load(dir.path()), WindowState { orb: docked, main });
        fs::write(
            dir.path().join(FILE),
            br#"{"layoutVersion":0,"orb":{"x":1,"y":2}}"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).orb, None);
        fs::write(dir.path().join(FILE), b"garbage").unwrap();
        assert_eq!(load(dir.path()).orb, None);
        assert!(update(dir.path(), |s| s.orb = orb).is_err());
        assert_eq!(fs::read(dir.path().join(FILE)).unwrap(), b"garbage");
    }

    #[test]
    fn future_layout_is_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let bytes = br#"{"layoutVersion":3,"orb":{"x":30,"y":50}}"#;
        fs::write(&path, bytes).unwrap();
        assert_eq!(load(dir.path()), WindowState::default());
        assert!(update(dir.path(), |s| s.main = None).is_err());
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
