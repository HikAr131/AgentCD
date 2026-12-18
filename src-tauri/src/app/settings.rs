//! `settings.json`: read tolerantly, never overwritten by defaults when it cannot be read.
use agentcd_core::{
    alerts::{Pause, Rules},
    SourceId,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const SCHEMA_VERSION: u32 = 2;
const FILE: &str = "settings.json";
const MAX_SETTINGS_BYTES: u64 = 1 << 20;
const MAX_PAUSE_MS: i64 = 999_999 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum OrbMode {
    #[default]
    Always,
    Foreground,
}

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
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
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
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Settings {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub language: Language,
    pub launch_at_login: bool,
    pub orb_visible: bool,
    pub orb_mode: OrbMode,
    pub edge_auto_hide: bool,
    /// The readout inside the Windows taskbar.
    pub taskbar_visible: bool,
    pub reset_style: ResetStyle,
    pub sources: SourceToggles,
    pub history_enabled: bool,
    pub history_days: u8,
    pub alerts: Rules,
    pub pause: Pause,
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
            language: Language::ZhCn,
            launch_at_login: false,
            orb_visible: true,
            orb_mode: OrbMode::Always,
            edge_auto_hide: false,
            taskbar_visible: true,
            reset_style: ResetStyle::Weekday,
            sources: SourceToggles::default(),
            history_enabled: false,
            history_days: 30,
            alerts: Rules::default(),
            pause: Pause::Off,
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

fn valid_pause(value: &Value, pause: &Pause, now: i64, patch: bool) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    match pause {
        Pause::Until { until_ms } => {
            object.len() == 2
                && (1..=253_402_300_799_999).contains(until_ms)
                && (!patch || (*until_ms > now && *until_ms <= now.saturating_add(MAX_PAUSE_MS)))
        }
        _ => object.len() == 1,
    }
}

// Struct deserialization also accepts positional arrays. Require named fields and cap
// collections before allocating the typed copy of a patch.
fn alert_shape(value: &Value) -> bool {
    let fields = |v: &Value| {
        v.is_object()
            && v.get("low")
                .is_none_or(|levels| levels.as_array().is_some_and(|a| a.len() <= 99))
            && v.get("before")
                .is_none_or(|levels| levels.as_array().is_some_and(|a| a.len() <= 3))
    };
    value.get("defaults").is_some_and(fields)
        && value
            .get("overrides")
            .and_then(Value::as_array)
            .is_some_and(|entries| {
                entries.len() <= 128
                    && entries.iter().all(|entry| {
                        entry.get("scope").is_some_and(|scope| {
                            scope.is_object()
                                && scope.get("period").is_none_or(Value::is_object)
                                && scope
                                    .get("modelKey")
                                    .is_none_or(|s| s.as_str().is_some_and(|s| s.len() <= 64))
                        }) && entry.get("rule").is_some_and(fields)
                    })
            })
}

fn parse(bytes: &[u8]) -> Option<(Settings, bool)> {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut value: Value = serde_json::from_slice(text).ok()?;
    let object = value.as_object_mut()?;
    let version = match object.get("schemaVersion") {
        None => 1,
        Some(value) => value.as_u64()?,
    };
    let legacy = version == 1;
    if !legacy && version != u64::from(SCHEMA_VERSION) {
        return None;
    }
    let mut low = true;
    let mut reset = true;
    if legacy {
        if let Some(value) = object.remove("notifyLow") {
            low = value.as_bool()?;
        }
        if let Some(value) = object.remove("notifyReset") {
            reset = value.as_bool()?;
        }
        object
            .entry("language")
            .or_insert_with(|| Value::String("system".into()));
        if [
            "alerts",
            "pause",
            "historyEnabled",
            "historyDays",
            "orbMode",
            "edgeAutoHide",
        ]
        .iter()
        .any(|field| object.contains_key(*field))
        {
            return None;
        }
    }
    if object.get("alerts").is_some_and(|a| !alert_shape(a))
        || object.get("sources").is_some_and(|s| !s.is_object())
    {
        return None;
    }
    let mut settings = serde_json::from_value::<Settings>(value.clone()).ok()?;
    if ![10, 20, 30].contains(&settings.low_threshold) {
        if !legacy {
            return None;
        }
        settings.low_threshold = 20;
    }
    if legacy {
        settings.alerts.defaults.low = if low {
            vec![settings.low_threshold]
        } else {
            vec![]
        };
        settings.alerts.defaults.reset = reset;
    }
    if !matches!(settings.history_days, 7 | 14 | 30)
        || !settings.alerts.validate()
        || value.get("pause").is_some_and(|p| {
            !valid_pause(
                p,
                &settings.pause,
                chrono::Utc::now().timestamp_millis(),
                false,
            )
        })
    {
        return None;
    }
    settings.schema_version = SCHEMA_VERSION;
    Some((settings, legacy))
}

fn read(file: &Path) -> io::Result<Vec<u8>> {
    if fs::metadata(file)?.len() > MAX_SETTINGS_BYTES {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    fs::read(file)
}

pub fn path(data: &Path) -> PathBuf {
    data.join(FILE)
}

/// Startup, including a possibly aborted updater handoff, never touches the existing file.
pub fn load(data: &Path) -> Loaded {
    let file = path(data);
    let bytes = match read(&file) {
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
    match parse(&bytes) {
        Some((settings, _)) => Loaded {
            settings,
            first_run: false,
        },
        None => {
            crate::log_warn!("settings unreadable or newer, preserving original");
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
    let backup = match read(&file) {
        Ok(bytes) => {
            let (_, legacy) = parse(&bytes).ok_or(io::ErrorKind::InvalidData)?;
            legacy.then_some(bytes)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let mut bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_SETTINGS_BYTES
        || !matches!(parse(&bytes), Some((ref verified, false)) if verified == settings)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let temp = data.join(format!("settings-{stamp}.tmp"));
    write_new(&temp, &bytes)?;
    let result = backup
        .map_or(Ok(()), |legacy| {
            write_new(&data.join(format!("settings.v1-{stamp}.json")), &legacy)
        })
        .and_then(|_| fs::rename(&temp, &file));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn write_new(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(file)?;
    let result = output.write_all(bytes).and_then(|_| output.sync_all());
    if result.is_err() {
        drop(output);
        let _ = fs::remove_file(file);
    }
    result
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
            "orbMode" => {
                next.orb_mode =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("orbMode"))?
            }
            "edgeAutoHide" => next.edge_auto_hide = as_bool(value, "edgeAutoHide")?,
            "taskbarVisible" => next.taskbar_visible = as_bool(value, "taskbarVisible")?,
            "resetStyle" => {
                next.reset_style =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("resetStyle"))?
            }
            "historyEnabled" => next.history_enabled = as_bool(value, "historyEnabled")?,
            "historyDays" => {
                let days = value.as_u64().ok_or(PatchError("historyDays"))?;
                if !matches!(days, 7 | 14 | 30)
                    || (days < u64::from(current.history_days) && patch.len() != 1)
                {
                    return Err(PatchError("historyDays"));
                }
                next.history_days = days as u8;
            }
            "alerts" => {
                if !alert_shape(value) {
                    return Err(PatchError("alerts"));
                }
                next.alerts =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("alerts"))?;
                if !next.alerts.validate() {
                    return Err(PatchError("alerts"));
                }
            }
            "pause" => {
                next.pause =
                    serde_json::from_value(value.clone()).map_err(|_| PatchError("pause"))?;
                if !valid_pause(
                    value,
                    &next.pause,
                    chrono::Utc::now().timestamp_millis(),
                    true,
                ) {
                    return Err(PatchError("pause"));
                }
            }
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
    fn broken_or_newer_file_is_never_overwritten_or_moved() {
        for content in [&b"{not json"[..], br#"{"schemaVersion":99}"#] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(path(dir.path()), content).unwrap();
            let loaded = load(dir.path());
            assert_eq!(loaded.settings, Settings::default());
            assert!(save(dir.path(), &loaded.settings).is_err());
            assert_eq!(fs::read(path(dir.path())).unwrap(), content);
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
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
            alerts: Rules {
                defaults: agentcd_core::alerts::Rule {
                    low: vec![10],
                    before: vec![],
                    reset: false,
                },
                ..Default::default()
            },
            low_threshold: 10,
            prompted_version: None,
            ..Settings::default()
        };
        assert_eq!(loaded.settings, expected);
        assert_eq!(SCHEMA_VERSION, 2);
        assert!(
            path(dir.path()).exists(),
            "an older file is read, not backed up"
        );

        let mut next = loaded.settings;
        next.prompted_version = Some("0.0.2".into());
        save(dir.path(), &next).unwrap();
        let written: Value = serde_json::from_slice(&fs::read(path(dir.path())).unwrap()).unwrap();
        assert_eq!(written["promptedVersion"], "0.0.2");
        assert_eq!(written["schemaVersion"], 2);
        assert_eq!(load(dir.path()).settings, next);
    }

    #[test]
    fn preserves_v1_until_first_successful_write_and_keeps_original_bytes() {
        for level in [10, 20, 30] {
            for enabled in [true, false] {
                let dir = tempfile::tempdir().unwrap();
                let legacy = json!({"schemaVersion":1, "language":"system", "notifyLow":enabled,
                    "lowThreshold":level, "notifyReset":false, "promptedVersion":"0.0.2"});
                let mut bytes = vec![0xef, 0xbb, 0xbf];
                bytes.extend(serde_json::to_vec(&legacy).unwrap());
                fs::write(path(dir.path()), &bytes).unwrap();
                let loaded = load(dir.path()).settings;
                assert_eq!(loaded.language, Language::System);
                assert_eq!(loaded.low_threshold, level);
                assert_eq!(
                    loaded.alerts.defaults.low,
                    if enabled { vec![level] } else { vec![] }
                );
                assert_eq!(loaded.prompted_version.as_deref(), Some("0.0.2"));
                assert!(!loaded.alerts.defaults.reset && loaded.alerts.defaults.before.is_empty());
                assert!(!loaded.history_enabled && !loaded.edge_auto_hide);
                assert_eq!(fs::read(path(dir.path())).unwrap(), bytes);
                assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
                let mut bad = loaded.clone();
                bad.history_days = 4;
                assert!(save(dir.path(), &bad).is_err());
                assert_eq!(fs::read(path(dir.path())).unwrap(), bytes);
                save(dir.path(), &loaded).unwrap();
                save(dir.path(), &loaded).unwrap();
                let backups: Vec<_> = fs::read_dir(dir.path())
                    .unwrap()
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with("settings.v1-"))
                    .collect();
                assert_eq!(backups.len(), 1);
                assert_eq!(fs::read(backups[0].path()).unwrap(), bytes);
                assert_eq!(load(dir.path()).settings, loaded);
            }
        }
    }

    #[test]
    fn rejects_invalid_and_mixed_destructive_patches() {
        let base = Settings::default();
        for patch in [
            json!({"historyEnabled":true,"historyDays":7}),
            json!({"alerts":[[[25],[],true],[]]}),
            json!({"alerts":{"defaults":[[25],[],false],"overrides":[]}}),
            json!({"historyDays":0}),
            json!({"orbMode":"app"}),
            json!({"notifyLow":true}),
            json!({"pause":{"mode":"manual","untilMs":0}}),
            json!({"pause":{"mode":"until","untilMs":1}}),
            json!({"pause":{"mode":"until","untilMs":i64::MAX}}),
            json!({"alerts":{"defaults":{"low":[1,100],"before":[],"reset":true},"overrides":[]}}),
            json!({"alerts":{"defaults":{"low":[10],"before":[20],"reset":true},"overrides":[]}}),
            json!({"alerts":{"defaults":{"low":vec![1;100],"before":[],"reset":true},"overrides":[]}}),
        ] {
            assert!(
                apply_patch(&base, patch.as_object().unwrap()).is_err(),
                "{patch}"
            );
        }
        let mut patch = json!({"alerts":base.alerts});
        for bad in [
            json!({"scope":{"source":"unknown"},"rule":{"reset":false}}),
            json!({"scope":{"source":"codex","modelKey":"Gemini"},"rule":{"low":[]}}),
            json!({"scope":{"source":"claude","modelKey":"unknown"},"rule":{"low":[]}}),
            json!({"scope":{"source":"claude","period":{"kind":"fiveHour","minutes":300}},"rule":{"low":[]}}),
            json!({"scope":{"source":"codex","modelKey":null},"rule":{"reset":true}}),
            json!({"scope":{"source":"codex"},"rule":{"reset":null}}),
            json!({"scope":{"source":"codex"},"rule":{"other":true}}),
        ] {
            patch["alerts"]["overrides"] = json!([bad]);
            assert!(
                apply_patch(&base, patch.as_object().unwrap()).is_err(),
                "{patch}"
            );
        }
        let good = json!({"pause":{"mode":"manual"},"orbMode":"foreground","edgeAutoHide":true,
            "alerts":{"defaults":{"low":[5,20,5,10],"before":[5,30],"reset":false},"overrides":[]}});
        let updated = apply_patch(&base, good.as_object().unwrap()).unwrap();
        assert_eq!(updated.alerts.defaults.low, vec![20, 10, 5]);
        assert_eq!(updated.alerts.defaults.before, vec![30, 5]);
        assert_eq!(updated.pause, Pause::Manual);
        assert_eq!(updated.orb_mode, OrbMode::Foreground);
        assert!(updated.edge_auto_hide);
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &updated).unwrap();
        assert_eq!(load(dir.path()).settings, updated);
    }
}
