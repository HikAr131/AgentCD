//! Reads the usage quotas that Codex, Claude and Antigravity leave on this computer.
//!
//! Every reader is read-only: it never reads credentials, tokens or cookies, and never talks to a
//! vendor's servers itself. A value that does not match the expected format is treated as absent.
//!
//! # Module map
//!
//! | Module | Source | Entry points |
//! | --- | --- | --- |
//! | [`model`] | shared types (UI contract, PLAN 4.3) | [`Snapshot`], [`QuotaWindow`], [`sort_windows`] |
//! | [`paths`] | default locations per platform | [`Paths::detect`], [`paths::find_agy`] |
//! | [`codex`] | `~/.codex` rollouts | [`CodexReader::read`], [`codex::read`], [`codex::fingerprint`] |
//! | [`claude_desktop`] | Claude Desktop's HTTP cache and local plan history | [`ClaudeDesktopReader::read`], `fingerprint`, `set_weekly_anchor` |
//! | [`claude_code`] | `.claude.json` `cachedUsageUtilization` | [`ClaudeCodeReader::read`], `weekly_anchor`, [`claude_code::plan_hint`] |
//! | [`antigravity`] | loopback server, else agy's `/usage` report | [`antigravity::read_server`], [`AgyRunner::run`] |
//! | [`process`] | running agents by executable name | [`process::running_agents`] |
//! | [`plan`] | plan display names | [`plan::display_plan`] |
//! | [`error`] | [`ReadError`] with stable [`ReadError::code`] | |
//!
//! # Calling it from the shell
//!
//! Readers block and do file or process I/O: call them from a worker thread.
//!
//! ```no_run
//! use agentcd_core::{antigravity, process, ClaudeDesktopReader, CodexReader, Paths, ScanMode};
//!
//! let paths = Paths::detect();
//! let mut codex = CodexReader::new(paths.codex_home.clone().unwrap());
//! let codex_now = codex.read(false); // re-parses only when the newest rollout changed
//!
//! let mut desktop = ClaudeDesktopReader::new(paths.claude_desktop_cache.clone().unwrap());
//! let last = desktop.fingerprint();
//! let claude_now = desktop.read(ScanMode::Full); // later: ScanMode::Quick when the fingerprint changed
//!
//! let own = antigravity::OwnPids::new(); // shared with the process detector
//! let agy = match antigravity::read_server(paths.gemini_home.as_deref().unwrap()) {
//!     Ok(Some(snapshot)) => Ok(snapshot),
//!     _ => antigravity::AgyRunner::new(paths.agy_binary.clone().unwrap(), own.clone()).run(),
//! };
//! let running = process::running_agents(&own.snapshot());
//! # let _ = (codex_now, last, claude_now, agy, running);
//! ```
//!
//! Errors: [`ReadError::code`] gives `notInstalled`, `noData`, `format`, `io`, `timeout`, `spawn`
//! or `unsupported`; [`ReadError::is_failure`] is `false` for the first two (UI statuses), and
//! [`ReadError::kind`] maps the rest to the UI's `app` / `environment` / `unknown`.

pub mod alerts;
pub mod analytics;
pub mod antigravity;
pub mod claude_code;
pub mod claude_desktop;
pub mod codex;
pub mod error;
mod fsutil;
pub mod model;
pub mod paths;
pub mod placement;
pub mod plan;
pub mod process;
pub mod time;

pub use antigravity::{AgyRunner, OwnPids};
pub use claude_code::ClaudeCodeReader;
pub use claude_desktop::cadence::WeeklyAnchor;
pub use claude_desktop::{Backend, CacheFingerprint, ClaudeDesktopReader, ScanMode};
pub use codex::CodexReader;
pub use error::{ErrorKind, ReadError, ReadResult};
pub use model::{sort_windows, Origin, QuotaWindow, Snapshot, SourceId, WindowKind};
pub use paths::Paths;
pub use process::Running;
