//! Automatic updates from GitHub (PLAN 4.4). The manifest format, signing and the file swap follow
//! Reforge's updater. Windows replaces the running exe; macOS only opens the release page after the
//! same signed manifest checks out.
#[cfg(not(windows))]
mod curl;
#[cfg(windows)]
mod files;
mod host;
mod manifest;
#[cfg(windows)]
mod network;
mod service;
#[cfg(windows)]
mod transaction;

#[cfg(windows)]
pub use host::finish_startup;
pub use host::{
    cancel, check_manual, emit, install, may_close_window, should_prompt, spawn_auto_check, EVENT,
};
pub use manifest::{Manifest, Version, RELEASE_PAGE};
use serde::Serialize;
pub use service::UpdateService;
#[cfg(windows)]
pub use transaction::{
    startup, HandoffOutcome, InstanceClaim, PreparedUpdate, StartupUpdate, AFTER_UPDATE, HEALED,
    UPDATE_FAILED,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Installing,
    Error,
}

/// Why an update step stopped. The UI owns the wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateError {
    /// The manifest could not be fetched.
    Network,
    /// The manifest is malformed or breaks a rule.
    Manifest,
    /// The manifest is not signed by a trusted key.
    Signature,
    /// The package could not be fetched.
    Download,
    /// The package does not match the manifest's size or SHA-256.
    Verify,
    /// A file next to the exe or in the data folder could not be written, renamed or removed.
    Replace,
    /// Another update step is running.
    Busy,
    Unknown,
}

impl UpdateError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Manifest => "manifest",
            Self::Signature => "signature",
            Self::Download => "download",
            Self::Verify => "verify",
            Self::Replace => "replace",
            Self::Busy => "busy",
            Self::Unknown => "unknown",
        }
    }
}

/// `install`: this process replaces itself (Windows). `download`: the release page opens (macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Install,
    Download,
}

impl Mode {
    pub const fn platform() -> Self {
        if cfg!(windows) {
            Self::Install
        } else {
            Self::Download
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub current: String,
    /// The verified newer version; kept through downloading, installing and their errors.
    pub version: Option<String>,
    pub notes: Vec<String>,
    pub mode: Mode,
    /// Set for a failed manual check or a failed install; an automatic check fails silently.
    pub error: Option<UpdateError>,
    /// The last download was cancelled by the user (the state is back to `available`).
    pub cancelled: bool,
}

impl UpdateStatus {
    pub fn initial(current: &str) -> Self {
        Self {
            state: UpdateState::Idle,
            current: current.to_string(),
            version: None,
            notes: Vec::new(),
            mode: Mode::platform(),
            error: None,
            cancelled: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum NetError {
    /// Connection, TLS, HTTP status, redirect count or time limit.
    Failed,
    /// A URL or redirect outside the allow-list.
    Untrusted,
    TooLarge,
    /// The destination could not be written.
    Write,
    Cancelled,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_serialises_in_the_ui_contract_shape() {
        let mut status = UpdateStatus::initial("0.0.1");
        status.state = UpdateState::UpToDate;
        status.error = Some(UpdateError::Signature);
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "state": "upToDate",
                "current": "0.0.1",
                "version": null,
                "notes": [],
                "mode": if cfg!(windows) { "install" } else { "download" },
                "error": "signature",
                "cancelled": false,
            })
        );
        for error in [
            UpdateError::Network,
            UpdateError::Manifest,
            UpdateError::Signature,
            UpdateError::Download,
            UpdateError::Verify,
            UpdateError::Replace,
            UpdateError::Busy,
            UpdateError::Unknown,
        ] {
            assert_eq!(serde_json::to_value(error).unwrap(), error.code());
        }
    }

    #[test]
    fn release_page_is_the_external_link_the_ui_opens() {
        assert_eq!(crate::app::external::url("releases"), Some(RELEASE_PAGE));
    }
}
