//! Claude Code: the usage response it cached in `.claude.json` (`cachedUsageUtilization`).
//!
//! Only `cachedUsageUtilization`, `oauthAccount.accountUuid`, `oauthAccount.organizationUuid`,
//! `oauthAccount.organizationType` and `oauthAccount.organizationRateLimitTier` are deserialized;
//! every other value is skipped unread. The two account uuids are compared in memory and dropped;
//! the organization uuid is reduced to an [`OrgTag`] at once.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use serde_json::Value;

use crate::claude_desktop::body::usage_windows;
use crate::claude_desktop::cadence::{OrgTag, WeeklyAnchor};
use crate::error::{ReadError, ReadResult};
use crate::fsutil::modified_ms;
use crate::model::{Origin, Snapshot, SourceId};
use crate::time::plausible_ms;

/// A config file larger than this is not read.
pub const MAX_FILE: u64 = 64 << 20;

#[derive(Default)]
struct Account {
    account_uuid: Option<Value>,
    organization_uuid: Option<Value>,
    organization_type: Option<Value>,
    rate_limit_tier: Option<Value>,
}

#[derive(Default)]
struct Config {
    cache: Option<Value>,
    account: Account,
}

struct AccountVisitor;

impl<'de> Visitor<'de> for AccountVisitor {
    type Value = Account;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Account, A::Error> {
        let mut account = Account::default();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "accountUuid" => account.account_uuid = Some(map.next_value()?),
                "organizationUuid" => account.organization_uuid = Some(map.next_value()?),
                "organizationType" => account.organization_type = Some(map.next_value()?),
                "organizationRateLimitTier" => account.rate_limit_tier = Some(map.next_value()?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(account)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Account, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Account::default())
    }

    fn visit_unit<E: de::Error>(self) -> Result<Account, E> {
        Ok(Account::default())
    }

    fn visit_none<E: de::Error>(self) -> Result<Account, E> {
        Ok(Account::default())
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Account, E> {
        Ok(Account::default())
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Account, E> {
        Ok(Account::default())
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Account, E> {
        Ok(Account::default())
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Account, E> {
        Ok(Account::default())
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<Account, E> {
        Ok(Account::default())
    }
}

impl<'de> Deserialize<'de> for Account {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Account, D::Error> {
        deserializer.deserialize_any(AccountVisitor)
    }
}

struct ConfigVisitor;

impl<'de> Visitor<'de> for ConfigVisitor {
    type Value = Config;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Config, A::Error> {
        let mut config = Config::default();
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "cachedUsageUtilization" => config.cache = Some(map.next_value()?),
                "oauthAccount" => config.account = map.next_value()?,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(config)
    }
}

impl<'de> Deserialize<'de> for Config {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Config, D::Error> {
        deserializer.deserialize_map(ConfigVisitor)
    }
}

fn parse_config(bytes: &[u8]) -> ReadResult<Config> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    serde_json::from_slice(bytes).map_err(|_| ReadError::format("config does not parse"))
}

fn uuid_of(value: Option<&Value>) -> Option<&str> {
    value?.as_str().filter(|s| !s.is_empty())
}

fn short_text(value: Option<&Value>) -> Option<&str> {
    value?
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 64 && !t.contains('/'))
}

/// `organizationType`, followed by `/organizationRateLimitTier` when there is one
/// (`claude_max/default_claude_max_20x`): the tier tells Max from Ultra.
fn organization_type(account: &Account) -> Option<String> {
    let kind = short_text(account.organization_type.as_ref())?;
    Some(match short_text(account.rate_limit_tier.as_ref()) {
        Some(tier) => format!("{kind}/{tier}"),
        None => kind.to_owned(),
    })
}

/// Parses the config's bytes into the cached usage snapshot. `plan` is the raw
/// `oauthAccount.organizationType` with its rate-limit tier (`claude_max/default_claude_max_20x`).
pub fn parse(bytes: &[u8]) -> ReadResult<Snapshot> {
    parse_with_anchor(bytes).map(|(snapshot, _)| snapshot)
}

/// [`parse`], with the weekly reset of the cached response as an anchor for Claude Desktop's
/// plan history. Kept however old the response is: a weekly reset repeats every week.
fn parse_with_anchor(bytes: &[u8]) -> ReadResult<(Snapshot, Option<WeeklyAnchor>)> {
    let config = parse_config(bytes)?;
    let cache = config
        .cache
        .as_ref()
        .and_then(Value::as_object)
        .ok_or(ReadError::NoData)?;
    let fetched = cache
        .get("fetchedAtMs")
        .and_then(Value::as_f64)
        .ok_or(ReadError::NoData)?;
    if !fetched.is_finite() {
        return Err(ReadError::NoData);
    }
    let fetched_ms = fetched.trunc() as i64;
    if !plausible_ms(fetched_ms) {
        return Err(ReadError::NoData);
    }
    let utilization = cache
        .get("utilization")
        .filter(|u| u.is_object())
        .ok_or(ReadError::NoData)?;
    let same_account = match (
        uuid_of(cache.get("accountUuid")),
        uuid_of(config.account.account_uuid.as_ref()),
    ) {
        (Some(cached), Some(current)) => cached == current,
        _ => true,
    };
    if !same_account {
        return Err(ReadError::NoData);
    }
    let windows = usage_windows(utilization)?;
    let snapshot = Snapshot::new(
        SourceId::Claude,
        Origin::ClaudeCodeCache,
        fetched_ms,
        organization_type(&config.account),
        windows,
    );
    let org = uuid_of(config.account.organization_uuid.as_ref()).and_then(OrgTag::of);
    let anchor = WeeklyAnchor::from_snapshot(&snapshot, org);
    Ok((snapshot, anchor))
}

fn read_bytes(config_file: &Path) -> ReadResult<Vec<u8>> {
    let bytes = crate::fsutil::read_capped(config_file, MAX_FILE)
        .map_err(|e| ReadError::from_io(&e, ReadError::NotInstalled))?;
    bytes.ok_or_else(|| ReadError::format("config file too large"))
}

/// Reads `cachedUsageUtilization` from a `.claude.json`.
pub fn read(config_file: &Path) -> ReadResult<Snapshot> {
    parse(&read_bytes(config_file)?)
}

fn read_with_anchor(config_file: &Path) -> ReadResult<(Snapshot, Option<WeeklyAnchor>)> {
    parse_with_anchor(&read_bytes(config_file)?)
}

/// The raw plan of the CLI's account (`claude_max/default_claude_max_20x`), as in [`parse`].
pub fn plan_hint(config_file: &Path) -> Option<String> {
    let config = parse_config(&read_bytes(config_file).ok()?).ok()?;
    organization_type(&config.account)
}

/// Re-reads when the file's size or modification time changes. A file that does not parse
/// (Claude Code rewrites it often) keeps the previous value and is read again next time.
#[derive(Debug)]
pub struct ClaudeCodeReader {
    path: PathBuf,
    seen: Option<(i64, u64)>,
    last: Option<ReadResult<Snapshot>>,
    anchor: Option<WeeklyAnchor>,
}

impl ClaudeCodeReader {
    pub fn new(config_file: impl Into<PathBuf>) -> ClaudeCodeReader {
        ClaudeCodeReader {
            path: config_file.into(),
            seen: None,
            last: None,
            anchor: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The weekly reset of the last cached response, however old, with its organization: for
    /// [`ClaudeDesktopReader::set_weekly_anchor`](crate::ClaudeDesktopReader::set_weekly_anchor).
    pub fn weekly_anchor(&self) -> Option<WeeklyAnchor> {
        self.anchor
    }

    /// Size and modification time; `None` when the file is missing.
    pub fn fingerprint(&self) -> Option<(i64, u64)> {
        std::fs::metadata(&self.path)
            .ok()
            .map(|m| (modified_ms(&m), m.len()))
    }

    pub fn read(&mut self, force: bool) -> ReadResult<Snapshot> {
        let Some(fingerprint) = self.fingerprint() else {
            self.seen = None;
            self.last = None;
            self.anchor = None;
            return Err(ReadError::NotInstalled);
        };
        if !force && self.seen == Some(fingerprint) {
            if let Some(last) = &self.last {
                return last.clone();
            }
        }
        let result = match read_with_anchor(&self.path) {
            Ok((snapshot, anchor)) => {
                self.anchor = anchor;
                Ok(snapshot)
            }
            Err(e) => {
                if !matches!(
                    e,
                    ReadError::Format(_) | ReadError::Io(_) | ReadError::Timeout
                ) {
                    self.anchor = None;
                }
                Err(e)
            }
        };
        match &result {
            Err(ReadError::Format(_)) | Err(ReadError::Io(_)) | Err(ReadError::Timeout) => {
                self.seen = None;
                if let Some(previous) = &self.last {
                    return previous.clone();
                }
            }
            _ => self.seen = Some(fingerprint),
        }
        self.last = Some(result.clone());
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::WindowKind;

    fn config(cache: &str, account: &str) -> String {
        format!(
            r#"{{"numStartups": 3, "projects": {{"x": {{"history": [1, 2, {{"a": "b"}}]}}}},
               "oauthAccount": {account}, "cachedUsageUtilization": {cache}, "tail": [null, true, 1.5]}}"#
        )
    }

    const CACHE: &str = r#"{"fetchedAtMs": 1794635153747.6, "accountUuid": "11111111-2222-3333-4444-555555555555",
        "utilization": {"five_hour": {"utilization": 42, "resets_at": "2026-11-14T06:19:59.593791+00:00"},
          "seven_day": {"utilization": 78, "resets_at": "2026-11-19T02:00:00.593809+00:00"},
          "seven_day_opus": null, "seven_day_sonnet": null,
          "limits": [{"kind": "weekly_scoped", "percent": 100, "resets_at": "2026-11-19T01:59:59.593936+00:00",
                      "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}}]}}"#;
    const ACCOUNT: &str = r#"{"accountUuid": "11111111-2222-3333-4444-555555555555", "emailAddress": "x@example.com",
        "organizationType": "claude_max", "nested": {"deep": [1, 2]}}"#;

    #[test]
    fn valid_cache() {
        let s = parse(config(CACHE, ACCOUNT).as_bytes()).unwrap();
        assert_eq!(s.origin, Origin::ClaudeCodeCache);
        assert_eq!(s.observed_ms, 1_794_635_153_747);
        assert_eq!(s.plan.as_deref(), Some("claude_max"));
        let kinds: Vec<_> = s.windows.iter().map(|w| (w.kind, w.name.clone())).collect();
        assert_eq!(
            kinds,
            vec![
                (WindowKind::FiveHour, None),
                (WindowKind::SevenDay, None),
                (WindowKind::ModelWeek, Some("Fable".to_owned()))
            ]
        );
        assert_eq!(s.windows[2].used_percent, 100.0);
    }

    #[test]
    fn plan_carries_the_rate_limit_tier() {
        let ultra = ACCOUNT.replace(
            r#""organizationType": "claude_max","#,
            r#""organizationType": "claude_max", "organizationRateLimitTier": "default_claude_max_20x","#,
        );
        let s = parse(config(CACHE, &ultra).as_bytes()).unwrap();
        assert_eq!(s.plan.as_deref(), Some("claude_max/default_claude_max_20x"));
        let odd = ACCOUNT.replace(
            r#""organizationType": "claude_max","#,
            r#""organizationType": "claude_max", "organizationRateLimitTier": null,"#,
        );
        assert_eq!(
            parse(config(CACHE, &odd).as_bytes())
                .unwrap()
                .plan
                .as_deref(),
            Some("claude_max")
        );
    }

    #[test]
    fn weekly_anchor_survives_an_unreadable_rewrite() {
        let org = ACCOUNT.replace(
            r#""organizationType""#,
            r#""organizationUuid": "aaaaaaaa-0000-4000-8000-000000000001", "organizationType""#,
        );
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".claude.json");
        std::fs::write(&path, config(CACHE, &org)).unwrap();
        let mut reader = ClaudeCodeReader::new(&path);
        assert!(reader.read(true).is_ok());
        let anchor = reader.weekly_anchor().unwrap();
        assert_eq!(anchor.resets_at_ms, 1_795_053_600_593);
        assert_eq!(anchor.observed_ms, 1_794_635_153_747);
        assert_eq!(
            anchor.org,
            OrgTag::of("AAAAAAAA-0000-4000-8000-000000000001")
        );
        std::fs::write(&path, b"{").unwrap();
        let _ = reader.read(true);
        assert_eq!(reader.weekly_anchor(), Some(anchor));
        std::fs::write(&path, br#"{"other": 1}"#).unwrap();
        let _ = reader.read(true);
        assert_eq!(reader.weekly_anchor(), None);
        std::fs::write(&path, config(CACHE, ACCOUNT)).unwrap();
        let _ = reader.read(true);
        assert_eq!(reader.weekly_anchor().unwrap().org, None);
    }

    #[test]
    fn account_checks() {
        let other = ACCOUNT.replace("11111111-2222", "99999999-2222");
        assert_eq!(
            parse(config(CACHE, &other).as_bytes()),
            Err(ReadError::NoData)
        );
        assert!(
            parse(config(CACHE, "null").as_bytes()).is_ok(),
            "missing current uuid"
        );
        assert!(parse(config(CACHE, r#""weird""#).as_bytes()).is_ok());
        assert!(parse(config(CACHE, r#"{"accountUuid": ""}"#).as_bytes()).is_ok());
    }

    #[test]
    fn invalid_caches() {
        let old = CACHE.replace("1794635153747.6", "12345");
        assert_eq!(
            parse(config(&old, ACCOUNT).as_bytes()),
            Err(ReadError::NoData)
        );
        let future = CACHE.replace("1794635153747.6", "5000000000000");
        assert_eq!(
            parse(config(&future, ACCOUNT).as_bytes()),
            Err(ReadError::NoData)
        );
        let not_obj = r#"{"fetchedAtMs": 1794635153747, "utilization": "x"}"#;
        assert_eq!(
            parse(config(not_obj, ACCOUNT).as_bytes()),
            Err(ReadError::NoData)
        );
        assert_eq!(
            parse(config("null", ACCOUNT).as_bytes()),
            Err(ReadError::NoData)
        );
        assert_eq!(parse(br#"{"other": 1}"#), Err(ReadError::NoData));
        assert!(matches!(
            parse(br#"{"cachedUsageUtilization": {"#),
            Err(ReadError::Format(_))
        ));
        assert!(matches!(parse(b"[1,2]"), Err(ReadError::Format(_))));
    }
}
