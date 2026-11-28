use std::fmt;

/// An agy version. Versions before [`MIN_VERSION`] sent an unknown slash command to the model as
/// a prompt, which spends the user's quota, so they never run the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

pub const MIN_VERSION: Version = Version {
    major: 1,
    minor: 1,
    patch: 11,
};

impl Version {
    /// `agy --version` output: the trimmed text must be exactly `<major>.<minor>.<patch>`.
    pub fn parse(output: &[u8]) -> Option<Version> {
        let text = std::str::from_utf8(output).ok()?.trim();
        let mut parts = text.split('.');
        let mut next = || -> Option<u32> {
            let part = parts.next()?;
            if part.is_empty() || part.len() > 6 || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            part.parse().ok()
        };
        let version = Version {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        if parts.next().is_some() {
            return None;
        }
        Some(version)
    }

    pub fn is_supported(self) -> bool {
        self >= MIN_VERSION
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate() {
        assert!(!Version::parse(b"1.1.10\n").unwrap().is_supported());
        assert!(Version::parse(b"1.1.11").unwrap().is_supported());
        assert!(Version::parse(b"1.5.18\r\n").unwrap().is_supported());
        assert!(Version::parse(b"2.0.0").unwrap().is_supported());
        assert_eq!(Version::parse(b"1.5.18").unwrap().to_string(), "1.5.18");
        for garbage in [
            &b"agy 1.5.18"[..],
            b"1.5",
            b"1.5.18.1",
            b"1.5.x",
            b"",
            b"v1.5.18",
            b"1..5",
            b"\xff\xfe",
        ] {
            assert_eq!(Version::parse(garbage), None, "{garbage:?}");
        }
    }
}
