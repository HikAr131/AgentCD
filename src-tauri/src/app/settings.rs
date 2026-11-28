//! `settings.json`: read tolerantly, never overwritten by defaults when it cannot be read.
use agentcd_core::SourceId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const SCHEMA_VERSION: u32 = 1;
const FILE: &str = "settings.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

/// How a reset more than a day away is written: `周五` or `1月10日`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ResetStyle {
    #[default]
    Weekday,
    Date,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceToggles {
    pub codex: bool,
    pub claude: bool,
    pub antigravity: bool,
}

impl Default for SourceToggles {
    fn default() -> Self {
        Self {
            codex: true,
            claude: true,
            antigravity: true,
        }
    }
}

impl SourceToggles {
    pub fn enabled(&self, source: SourceId) -> bool {
        match source {
            SourceId::Codex => self.codex,
            SourceId::Claude => self.claude,
            SourceId::Antigravity => self.antigravity,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub language: Language,
    pub launch_at_login: bool,
    pub orb_visible: bool,
    /// The readout inside the Windows taskbar.
    pub taskbar_visible: bool,
    pub reset_style: ResetStyle,
    pub sources: SourceToggles,
    pub notify_reset: bool,
    pub notify_low: bool,
    pub low_threshold: u8,
    /// The last version the update window opened for by itself. Written only by the updater;
    /// `apply_patch` refuses it.
    pub prompted_version: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            appearance: Appearance::System,
            language: Language::System,
            launch_at_login: false,
            orb_visible: true,
            taskbar_visible: true,
            reset_style: ResetStyle::Weekday,
            sources: SourceToggles::default(),
            notify_reset: true,
            notify_low: true,
            low_threshold: 20,
            prompted_version: None,
        }
    }
}

pub struct Loaded {
    pub settings: Settings,
    /// No file existed: this is the first launch.
    pub first_run: bool,
}

fn sanitize(mut settings: Settings) -> Settings {
    if ![10, 20, 30].contains(&settings.low_threshold) {
        settings.low_threshold = 20;
    }
    settings.schema_version = SCHEMA_VERSION;
    settings
}

pub fn path(data: &Path) -> PathBuf {
    data.join(FILE)
}

/// Reads `settings.json`. A file that cannot be parsed, or that comes from a newer schema, is
/// renamed to `settings.broken-<time>.json` and defaults are used without writing them back.
pub fn load(data: &Path) -> Loaded {
    let file = path(data);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Loaded {
                settings: Settings::default(),
                first_run: true,
            }
        }
        Err(error) => {
            crate::log_warn!("settings unreadable: {:?}", error.kind());
            return Loaded {
                settings: Settings::default(),
                first_run: false,
            };
        }
    };
    // Editors such as Notepad and PowerShell 5 may save it with a UTF-8 BOM.
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let parsed = serde_json::from_slice::<Value>(text)
        .ok()
        .filter(|value| {
            value
                .get("schemaVersion")
                .and_then(Value::as_u64)
                .is_none_or(|version| version <= u64::from(SCHEMA_VERSION))
        })
        .and_then(|value| serde_json::from_value::<Settings>(value).ok());
    match parsed {
        Some(settings) => Loaded {
            settings: sanitize(settings),
            first_run: false,
        },
        None => {
            let backup = data.join(format!(
                "settings.broken-{}.json",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            ));
            let moved = fs::rename(&file, &backup).is_ok();
            crate::log_warn!("settings could not be parsed; backed up: {moved}");
            Loaded {
                settings: Settings::default(),
                first_run: false,
            }
        }
    }
}

pub fn save(data: &Path, settings: &Settings) -> std::io::Result<()> {
    fs::create_dir_all(data)?;
    let file = path(data);
    let temp = data.join("settings.json.tmp");
    let mut bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    fs::write(&temp, bytes)?;
    fs::rename(&temp, &file)
}

#[derive(Debug, PartialEq, Eq)]
pub struct PatchError(pub &'static str);

fn as_bool(value: &Value, key: &'static str) -> Result<bool, PatchError> {
    value.as_bool().ok_or(PatchError(key))
}

/// Applies a partial update coming from the UI. Unknown keys and wrong types are rejected, so a
/// bad patch changes nothing.
pub fn apply_patch(current: &Settings, patch: &Map<String, Value>) -> Result<Settings, PatchError> {
    let mut next = current.clone();
    for (key, value) in patch {
        match key.as_str() {
            "appearance" => {
                next.appearance =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("appearance"))?
            }
            "language" => {
                next.language =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("language"))?
            }
            "launchAtLogin" => next.launch_at_login = as_bool(value, "launchAtLogin")?,
            "orbVisible" => next.orb_visible = as_bool(value, "orbVisible")?,
            "taskbarVisible" => next.taskbar_visible = as_bool(value, "taskbarVisible")?,
            "resetStyle" => {
                next.reset_style =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("resetStyle"))?
            }
            "notifyReset" => next.notify_reset = as_bool(value, "notifyReset")?,
            "notifyLow" => next.notify_low = as_bool(value, "notifyLow")?,
            "lowThreshold" => {
                let threshold = value.as_u64().ok_or(PatchError("lowThreshold"))?;
                if ![10, 20, 30].contains(&threshold) {
                    return Err(PatchError("lowThreshold"));
                }
                next.low_threshold = threshold as u8;
            }
            "sources" => {
                let object = value.as_object().ok_or(PatchError("sources"))?;
                for (source, enabled) in object {
                    let enabled = as_bool(enabled, "sources")?;
                    match SourceId::from_key(source) {
                        Some(SourceId::Codex) => next.sources.codex = enabled,
                        Some(SourceId::Claude) => next.sources.claude = enabled,
                        Some(SourceId::Antigravity) => next.sources.antigravity = enabled,
                        None => return Err(PatchError("sources")),
                    }
                }
            }
            _ => return Err(PatchError("unknown")),
        }
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_file_is_first_run_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = load(dir.path());
        assert!(loaded.first_run);
        assert_eq!(loaded.settings, Settings::default());
    }

    #[test]
    fn round_trips_and_fills_missing_fields() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            path(dir.path()),
            br#"{"schemaVersion":1,"appearance":"dark","lowThreshold":30}"#,
        )
        .unwrap();
        let loaded = load(dir.path());
        assert!(!loaded.first_run);
        assert_eq!(loaded.settings.appearance, Appearance::Dark);
        assert_eq!(loaded.settings.low_threshold, 30);
        assert!(loaded.settings.orb_visible);
        save(dir.path(), &loaded.settings).unwrap();
        assert_eq!(load(dir.path()).settings, loaded.settings);
    }

    #[test]
    fn a_file_saved_with_a_bom_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            path(dir.path()),
            b"\xEF\xBB\xBF{\"schemaVersion\":1,\"appearance\":\"dark\"}",
        )
        .unwrap();
        let loaded = load(dir.path());
        assert_eq!(loaded.settings.appearance, Appearance::Dark);
        assert!(fs::read_dir(dir.path()).unwrap().all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("broken")));
    }

    #[test]
    fn broken_or_newer_file_is_backed_up_not_overwritten() {
        for content in [&b"{not json"[..], br#"{"schemaVersion":99}"#] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(path(dir.path()), content).unwrap();
            let loaded = load(dir.path());
            assert_eq!(loaded.settings, Settings::default());
            assert!(!path(dir.path()).exists());
            let backups: Vec<_> = fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("settings.broken-")
                })
                .collect();
            assert_eq!(backups.len(), 1);
            assert_eq!(fs::read(backups[0].path()).unwrap(), content);
        }
    }

    #[test]
    fn invalid_threshold_falls_back_to_default() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(path(dir.path()), br#"{"lowThreshold":55}"#).unwrap();
        assert_eq!(load(dir.path()).settings.low_threshold, 20);
    }

    #[test]
    fn patch_applies_known_keys_and_rejects_bad_input() {
        let base = Settings::default();
        let patch = json!({"appearance":"light","sources":{"claude":false},"lowThreshold":10});
        let next = apply_patch(&base, patch.as_object().unwrap()).unwrap();
        assert_eq!(next.appearance, Appearance::Light);
        assert!(!next.sources.claude && next.sources.codex);
        assert_eq!(next.low_threshold, 10);
        for bad in [
            json!({"lowThreshold":15}),
            json!({"appearance":"blue"}),
            json!({"sources":{"cursor":true}}),
            json!({"orbVisible":"yes"}),
            json!({"schemaVersion":2}),
            json!({"promptedVersion":"9.9.9"}),
            json!({"promptedVersion":null}),
        ] {
            assert!(
                apply_patch(&base, bad.as_object().unwrap()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_file_from_before_prompted_version_loads_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let older = json!({
            "schemaVersion": 1,
            "appearance": "dark",
            "language": "en",
            "launchAtLogin": true,
            "orbVisible": false,
            "taskbarVisible": false,
            "resetStyle": "date",
            "sources": {"codex": true, "claude": false, "antigravity": true},
            "notifyReset": false,
            "notifyLow": true,
            "lowThreshold": 10
        });
        fs::write(path(dir.path()), serde_json::to_vec(&older).unwrap()).unwrap();
        let loaded = load(dir.path());
        assert!(!loaded.first_run);
        let expected = Settings {
            schema_version: 1,
            appearance: Appearance::Dark,
            language: Language::En,
            launch_at_login: true,
            orb_visible: false,
            taskbar_visible: false,
            reset_style: ResetStyle::Date,
            sources: SourceToggles {
                codex: true,
                claude: false,
                antigravity: true,
            },
            notify_reset: false,
            notify_low: true,
            low_threshold: 10,
            prompted_version: None,
        };
        assert_eq!(loaded.settings, expected);
        assert_eq!(SCHEMA_VERSION, 1);
        assert!(
            path(dir.path()).exists(),
            "an older file is read, not backed up"
        );

        let mut next = loaded.settings;
        next.prompted_version = Some("0.0.2".into());
        save(dir.path(), &next).unwrap();
        let written: Value = serde_json::from_slice(&fs::read(path(dir.path())).unwrap()).unwrap();
        assert_eq!(written["promptedVersion"], "0.0.2");
        assert_eq!(written["schemaVersion"], 1);
        assert_eq!(load(dir.path()).settings, next);
    }
}
