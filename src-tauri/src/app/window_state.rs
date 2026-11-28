//! `window-state.json`: where the orb was left. Versioned so a layout change can drop old values.
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

const FILE: &str = "window-state.json";
const LAYOUT_VERSION: u32 = 1;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct WindowState {
    pub orb: Option<(f64, f64)>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    layout_version: u32,
    orb: Option<Point>,
}

#[derive(Serialize, Deserialize)]
struct Point {
    x: f64,
    y: f64,
}

pub fn load(data: &Path) -> WindowState {
    let Ok(bytes) = fs::read(data.join(FILE)) else {
        return WindowState::default();
    };
    match serde_json::from_slice::<Stored>(&bytes) {
        Ok(stored) if stored.layout_version == LAYOUT_VERSION => WindowState {
            orb: stored
                .orb
                .filter(|point| point.x.is_finite() && point.y.is_finite())
                .map(|point| (point.x, point.y)),
        },
        _ => WindowState::default(),
    }
}

pub fn save(data: &Path, state: &WindowState) -> std::io::Result<()> {
    fs::create_dir_all(data)?;
    let stored = Stored {
        layout_version: LAYOUT_VERSION,
        orb: state.orb.map(|(x, y)| Point { x, y }),
    };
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
        save(
            dir.path(),
            &WindowState {
                orb: Some((12.0, 34.0)),
            },
        )
        .unwrap();
        assert_eq!(load(dir.path()).orb, Some((12.0, 34.0)));
        fs::write(
            dir.path().join(FILE),
            br#"{"layoutVersion":0,"orb":{"x":1,"y":2}}"#,
        )
        .unwrap();
        assert_eq!(load(dir.path()).orb, None);
        fs::write(dir.path().join(FILE), b"garbage").unwrap();
        assert_eq!(load(dir.path()).orb, None);
    }
}
