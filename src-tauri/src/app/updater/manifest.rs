//! The signed update manifest: an envelope `{kid, payload, signature}` whose base64 payload is the
//! JSON `Manifest`. The signature is checked over the payload bytes before they are parsed.
use super::UpdateError;
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt};
use url::Url;

pub const MANIFEST_LIMIT: usize = 256 * 1024;
pub const PACKAGE_LIMIT: u64 = 256 * 1024 * 1024;
pub const RELEASE_PAGE: &str = "https://github.com/HikAr131/AgentCD/releases/latest";
const MANIFEST_URL: &str = "https://raw.githubusercontent.com/HikAr131/AgentCD/main/update.json";
const DOWNLOAD_PREFIX: &str = "/HikAr131/AgentCD/releases/download/";
const PACKAGE_SUFFIX: &str = "/AgentCD.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u32; 3]);

impl Version {
    /// `1`, `1.2`, `1.2.3` with an optional leading `v`; each part is a plain decimal number.
    pub fn parse(text: &str) -> Result<Self, UpdateError> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let parts: Vec<_> = text.split('.').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(UpdateError::Manifest);
        }
        let mut value = [0; 3];
        for (i, part) in parts.iter().enumerate() {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(UpdateError::Manifest);
            }
            value[i] = part.parse().map_err(|_| UpdateError::Manifest)?;
        }
        Ok(Self(value))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0[0], self.0[1], self.0[2])
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Package {
    pub urls: Vec<String>,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub package: Package,
    pub release_page: String,
}

#[derive(Deserialize)]
struct Envelope {
    kid: String,
    payload: String,
    signature: String,
}

#[derive(Clone)]
pub struct Channel {
    pub manifests: Vec<String>,
    pub keys: BTreeMap<String, String>,
    pub test: bool,
}

impl Channel {
    pub fn production() -> Result<Self, UpdateError> {
        Ok(Self {
            manifests: vec![MANIFEST_URL.into()],
            keys: serde_json::from_str(include_str!("../../../update-keys-public.json"))
                .map_err(|_| UpdateError::Unknown)?,
            test: false,
        })
    }

    /// Development builds accept `--update-manifest-url <loopback url>` with the test key.
    pub fn from_process() -> Result<Self, UpdateError> {
        #[cfg(debug_assertions)]
        {
            let args: Vec<_> = std::env::args().collect();
            if let Some(at) = args.iter().position(|arg| arg == "--update-manifest-url") {
                let url = args.get(at + 1).ok_or(UpdateError::Manifest)?.clone();
                if !loopback(&Url::parse(&url).map_err(|_| UpdateError::Manifest)?) {
                    return Err(UpdateError::Manifest);
                }
                return Ok(Self {
                    manifests: vec![url],
                    keys: serde_json::from_str(include_str!("test-key-public.json"))
                        .map_err(|_| UpdateError::Unknown)?,
                    test: true,
                });
            }
        }
        Self::production()
    }

    /// `download` covers the package and its redirects; otherwise only the manifest URL itself.
    pub fn allow(&self, text: &str, download: bool, redirect: bool) -> bool {
        let Ok(url) = Url::parse(text) else {
            return false;
        };
        if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return false;
        }
        if self.test {
            return loopback(&url);
        }
        if url.scheme() != "https" || url.port().is_some() {
            return false;
        }
        let host = url.host_str().unwrap_or("");
        if download {
            if redirect && host != "github.com" {
                return matches!(
                    host,
                    "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                );
            }
            return host == "github.com"
                && url.path().starts_with(DOWNLOAD_PREFIX)
                && url.path().ends_with(PACKAGE_SUFFIX)
                && url.query().is_none()
                && !url.path().contains('%');
        }
        self.manifests.iter().any(|allowed| allowed == text)
    }
}

fn loopback(url: &Url) -> bool {
    url.scheme() == "http"
        && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "::1"))
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

/// `Ok(None)` when the signed manifest is valid but not newer than `current`.
pub fn verify(
    bytes: &[u8],
    channel: &Channel,
    current: Version,
) -> Result<Option<Manifest>, UpdateError> {
    let invalid = UpdateError::Manifest;
    if bytes.len() > MANIFEST_LIMIT {
        return Err(invalid);
    }
    let envelope: Envelope = serde_json::from_slice(bytes).map_err(|_| invalid)?;
    let key = channel
        .keys
        .get(&envelope.kid)
        .ok_or(UpdateError::Signature)?;
    let payload = STANDARD.decode(&envelope.payload).map_err(|_| invalid)?;
    let key: [u8; 32] = STANDARD
        .decode(key)
        .map_err(|_| invalid)?
        .try_into()
        .map_err(|_| invalid)?;
    let signature =
        Signature::from_slice(&STANDARD.decode(&envelope.signature).map_err(|_| invalid)?)
            .map_err(|_| invalid)?;
    VerifyingKey::from_bytes(&key)
        .map_err(|_| invalid)?
        .verify_strict(&payload, &signature)
        .map_err(|_| UpdateError::Signature)?;
    let manifest: Manifest = serde_json::from_slice(&payload).map_err(|_| invalid)?;
    let version = Version::parse(&manifest.version)?;
    if manifest.format != 1
        || manifest.notes.len() > 16_384
        || manifest.package.size == 0
        || manifest.package.size > PACKAGE_LIMIT
        || manifest.package.sha256.len() != 64
        || !manifest
            .package
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
        || manifest.package.urls.is_empty()
        || manifest.package.urls.len() > 4
        || !manifest
            .package
            .urls
            .iter()
            .all(|url| channel.allow(url, true, false))
        || manifest.release_page != RELEASE_PAGE
    {
        return Err(invalid);
    }
    if version <= current {
        return Ok(None);
    }
    Ok(Some(manifest))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    pub fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    pub fn channel_for(key: &SigningKey) -> Channel {
        let mut keys = BTreeMap::new();
        keys.insert(
            "k1".to_string(),
            STANDARD.encode(key.verifying_key().to_bytes()),
        );
        Channel {
            manifests: vec![MANIFEST_URL.into()],
            keys,
            test: false,
        }
    }

    pub fn payload(version: &str) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "format": 1,
            "version": version,
            "notes": "First line\n\n  Second line  \r\n",
            "unknownField": "must remain compatible",
            "package": {
                "urls": ["https://github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe"],
                "size": 3,
                "sha256": "0".repeat(64),
            },
            "release_page": RELEASE_PAGE,
        }))
        .unwrap()
    }

    pub fn envelope(key: &SigningKey, kid: &str, payload: &[u8]) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "kid": kid,
            "payload": STANDARD.encode(payload),
            "signature": STANDARD.encode(key.sign(payload).to_bytes()),
        }))
        .unwrap()
    }

    #[test]
    fn rfc8032_empty_message_vector() {
        fn hex(s: &str) -> Vec<u8> {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
                .collect()
        }
        let key: [u8; 32] = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
            .try_into()
            .unwrap();
        let signature = Signature::from_slice(&hex(concat!(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155",
            "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        )))
        .unwrap();
        VerifyingKey::from_bytes(&key)
            .unwrap()
            .verify_strict(b"", &signature)
            .unwrap();
        assert!(VerifyingKey::from_bytes(&key)
            .unwrap()
            .verify_strict(b"x", &signature)
            .is_err());
    }

    #[test]
    fn version_comparison_is_numeric_and_accepts_short_versions() {
        assert!(Version::parse("1.10.0").unwrap() > Version::parse("v1.9").unwrap());
        assert_eq!(Version::parse("v0.1").unwrap().to_string(), "0.1.0");
        assert_eq!(Version::parse("2").unwrap(), Version([2, 0, 0]));
        for bad in [
            "",
            "v",
            "1.",
            ".1",
            "1.2.3.4",
            "1.-2",
            "1.2b",
            " 1.2",
            "99999999999",
        ] {
            assert!(Version::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn production_keys_parse_and_include_the_backup_key() {
        let channel = Channel::production().unwrap();
        assert!(channel.keys.contains_key("f1") && channel.keys.contains_key("f2"));
        assert!(!channel.keys.contains_key("t1"));
        assert_eq!(channel.manifests, [MANIFEST_URL]);
        assert!(!channel.test);
    }

    #[test]
    fn signed_newer_manifest_is_available_and_older_or_equal_is_not() {
        let key = signing_key();
        let channel = channel_for(&key);
        let current = Version::parse("0.0.1").unwrap();
        let manifest = verify(&envelope(&key, "k1", &payload("0.0.2")), &channel, current)
            .unwrap()
            .unwrap();
        assert_eq!(manifest.version, "0.0.2");
        for old in ["0.0.1", "0.0.0", "v0.0.1"] {
            assert!(
                verify(&envelope(&key, "k1", &payload(old)), &channel, current)
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn signature_is_checked_before_the_payload_is_parsed() {
        let key = signing_key();
        let channel = channel_for(&key);
        let current = Version([0, 0, 1]);
        // Signed garbage parses only after the signature holds: it is a manifest error.
        assert_eq!(
            verify(&envelope(&key, "k1", b"{not json"), &channel, current).unwrap_err(),
            UpdateError::Manifest
        );
        // Tampered garbage never reaches the parser: it is a signature error.
        let mut bytes: serde_json::Value =
            serde_json::from_slice(&envelope(&key, "k1", &payload("0.0.2"))).unwrap();
        let mut tampered = payload("0.0.2");
        tampered[0] = b'!';
        bytes["payload"] = STANDARD.encode(&tampered).into();
        assert_eq!(
            verify(&serde_json::to_vec(&bytes).unwrap(), &channel, current).unwrap_err(),
            UpdateError::Signature
        );
        let other = SigningKey::from_bytes(&[9u8; 32]);
        assert_eq!(
            verify(
                &envelope(&other, "k1", &payload("0.0.2")),
                &channel,
                current
            )
            .unwrap_err(),
            UpdateError::Signature
        );
        assert_eq!(
            verify(&envelope(&key, "f9", &payload("0.0.2")), &channel, current).unwrap_err(),
            UpdateError::Signature
        );
    }

    #[test]
    fn invalid_fields_or_oversize_never_become_available() {
        let key = signing_key();
        let channel = channel_for(&key);
        let current = Version([0, 0, 1]);
        let base: serde_json::Value = serde_json::from_slice(&payload("0.0.2")).unwrap();
        type Edit = Box<dyn Fn(&mut serde_json::Value)>;
        let edits: Vec<Edit> = vec![
            Box::new(|m| m["format"] = 2.into()),
            Box::new(|m| m["version"] = "next".into()),
            Box::new(|m| m["package"]["size"] = 0.into()),
            Box::new(|m| m["package"]["size"] = (PACKAGE_LIMIT + 1).into()),
            Box::new(|m| m["package"]["sha256"] = "z".repeat(64).into()),
            Box::new(|m| m["package"]["urls"] = serde_json::json!([])),
            Box::new(|m| {
                m["package"]["urls"] =
                    serde_json::json!(["https://example.com/HikAr131/AgentCD.exe"])
            }),
            Box::new(|m| m["release_page"] = "https://example.com/".into()),
        ];
        for edit in edits {
            let mut manifest = base.clone();
            edit(&mut manifest);
            let bytes = envelope(&key, "k1", &serde_json::to_vec(&manifest).unwrap());
            assert_eq!(
                verify(&bytes, &channel, current).unwrap_err(),
                UpdateError::Manifest,
                "{manifest}"
            );
        }
        assert_eq!(
            verify(&vec![b' '; MANIFEST_LIMIT + 1], &channel, current).unwrap_err(),
            UpdateError::Manifest
        );
    }

    #[test]
    fn url_policy_rejects_credentials_foreign_repos_and_nonloopback_test_host() {
        let c = Channel::production().unwrap();
        assert!(c.allow(
            "https://github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe",
            true,
            false
        ));
        for url in [
            "https://github.com.evil/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe",
            "https://github.com/evil/AgentCD/releases/download/v0.0.2/AgentCD.exe",
            "https://github.com/HikAr131/AgentCD-history/releases/download/v0.0.2/AgentCD.exe",
            "http://github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe",
            "https://user@github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe",
            "https://github.com:8443/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe",
            "https://github.com/HikAr131/AgentCD/releases/download/v0.0.2/AgentCD.exe?x=1",
            "https://github.com/HikAr131/AgentCD/releases/download/v0.0.2/Other.exe",
            "https://github.com/HikAr131/AgentCD/releases/download/v0.0.2/%41gentCD.exe",
            "https://objects.githubusercontent.com/AgentCD.exe",
        ] {
            assert!(!c.allow(url, true, false), "{url}");
        }
        assert!(c.allow(
            "https://objects.githubusercontent.com/github-production-release-asset/1?sig=x",
            true,
            true
        ));
        assert!(!c.allow("https://evil.example/AgentCD.exe", true, true));
        assert!(c.allow(MANIFEST_URL, false, false));
        assert!(!c.allow(
            "https://raw.githubusercontent.com/HikAr131/AgentCD/dev/update.json",
            false,
            true
        ));
        assert!(!loopback(
            &Url::parse("http://localhost:8424/update.json").unwrap()
        ));
        assert!(loopback(
            &Url::parse("http://127.0.0.1:8424/update.json").unwrap()
        ));
        let test = Channel {
            test: true,
            ..c.clone()
        };
        assert!(!test.allow(MANIFEST_URL, false, false));
        assert!(test.allow("http://127.0.0.1:9/AgentCD.exe", true, false));
    }
}
