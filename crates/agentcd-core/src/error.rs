use std::fmt;

/// Why a reader produced no snapshot. Messages are fixed descriptions: they never carry file
/// contents, paths, tokens or account ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The agent's folder, file or binary does not exist on this computer.
    NotInstalled,
    /// The agent is installed but has left no usable quota record yet.
    NoData,
    /// A record exists but does not match the known format.
    Format(String),
    /// The file system refused or failed a read (kind only, e.g. `PermissionDenied`).
    Io(String),
    /// A child process or loopback request took too long.
    Timeout,
    /// A child process could not be started or supervised.
    Spawn(String),
    /// The installed agent version (or this platform) is not supported by the reader.
    Unsupported,
}

/// Who is likely to fix an error, for the UI's `error.kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The agent changed its format or version: an AgentCD or agent update fixes it.
    App,
    /// The computer refused something (permissions, a slow disk, a blocked process).
    Environment,
    Unknown,
}

impl ErrorKind {
    pub fn key(self) -> &'static str {
        match self {
            ErrorKind::App => "app",
            ErrorKind::Environment => "environment",
            ErrorKind::Unknown => "unknown",
        }
    }
}

impl ReadError {
    pub(crate) fn format(message: &str) -> ReadError {
        ReadError::Format(message.to_owned())
    }

    pub(crate) fn spawn(message: &str) -> ReadError {
        ReadError::Spawn(message.to_owned())
    }

    /// Maps an I/O error to `Io` with its kind only; a missing file maps to `missing`.
    pub(crate) fn from_io(error: &std::io::Error, missing: ReadError) -> ReadError {
        match error.kind() {
            std::io::ErrorKind::NotFound => missing,
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => ReadError::Timeout,
            kind => ReadError::Io(format!("{kind:?}")),
        }
    }

    /// Stable code for the UI and logs.
    pub fn code(&self) -> &'static str {
        match self {
            ReadError::NotInstalled => "notInstalled",
            ReadError::NoData => "noData",
            ReadError::Format(_) => "format",
            ReadError::Io(_) => "io",
            ReadError::Timeout => "timeout",
            ReadError::Spawn(_) => "spawn",
            ReadError::Unsupported => "unsupported",
        }
    }

    /// `false` for the two states the UI shows as a status rather than an error.
    pub fn is_failure(&self) -> bool {
        !matches!(self, ReadError::NotInstalled | ReadError::NoData)
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            ReadError::Format(_) | ReadError::Unsupported => ErrorKind::App,
            ReadError::Io(_) | ReadError::Timeout | ReadError::Spawn(_) => ErrorKind::Environment,
            ReadError::NotInstalled | ReadError::NoData => ErrorKind::Unknown,
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Format(detail) | ReadError::Io(detail) | ReadError::Spawn(detail) => {
                write!(f, "{}: {detail}", self.code())
            }
            _ => f.write_str(self.code()),
        }
    }
}

impl std::error::Error for ReadError {}

pub type ReadResult<T> = Result<T, ReadError>;
