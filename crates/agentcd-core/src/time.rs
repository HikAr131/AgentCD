//! Time helpers: epoch milliseconds, ISO 8601 and HTTP dates. No time-zone database is needed:
//! every accepted format carries its own offset.

use std::time::{SystemTime, UNIX_EPOCH};

/// The current time in epoch milliseconds.
pub fn now_ms() -> i64 {
    system_time_ms(SystemTime::now()).unwrap_or(0)
}

/// A `SystemTime` in epoch milliseconds, `None` before 1970 or out of range.
pub fn system_time_ms(time: SystemTime) -> Option<i64> {
    let millis = time.duration_since(UNIX_EPOCH).ok()?.as_millis();
    i64::try_from(millis).ok()
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn digits(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || bytes.len() > 9 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(
        bytes
            .iter()
            .fold(0u32, |acc, b| acc * 10 + u32::from(b - b'0')),
    )
}

fn civil_ms(year: i64, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    // A leap second (60) is accepted and folded into the next second.
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let secs = days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
    secs.checked_mul(1000)
}

/// Parses `YYYY-MM-DDTHH:MM:SS[.fraction](Z|±HH:MM|±HHMM)` into epoch milliseconds.
/// An offset is required; up to 9 fraction digits are accepted.
pub fn parse_iso8601_ms(text: &str) -> Option<i64> {
    let b = text.trim().as_bytes();
    if b.len() < 20 {
        return None;
    }
    if b[4] != b'-' || b[7] != b'-' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    if !matches!(b[10], b'T' | b't' | b' ') {
        return None;
    }
    let year = i64::from(digits(&b[0..4])?);
    let month = digits(&b[5..7])?;
    let day = digits(&b[8..10])?;
    let hour = digits(&b[11..13])?;
    let minute = digits(&b[14..16])?;
    let second = digits(&b[17..19])?;
    let mut rest = &b[19..];
    let mut frac_ms = 0i64;
    if rest.first() == Some(&b'.') {
        let len = rest[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if len == 0 || len > 9 {
            return None;
        }
        let frac = &rest[1..1 + len];
        let mut ms = 0i64;
        for i in 0..3 {
            ms = ms * 10 + frac.get(i).map(|d| i64::from(d - b'0')).unwrap_or(0);
        }
        frac_ms = ms;
        rest = &rest[1 + len..];
    }
    let offset_secs = match rest {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] | [sign @ (b'+' | b'-'), h1, h2, m1, m2] => {
            let h = digits(&[*h1, *h2])?;
            let m = digits(&[*m1, *m2])?;
            if h > 23 || m > 59 {
                return None;
            }
            let secs = i64::from(h * 3600 + m * 60);
            if *sign == b'+' {
                secs
            } else {
                -secs
            }
        }
        _ => return None,
    };
    let base = civil_ms(year, month, day, hour, minute, second)?;
    Some(base + frac_ms - offset_secs * 1000)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Parses an RFC 7231 IMF-fixdate (`Fri, 27 Nov 2026 13:55:00 GMT`) into epoch milliseconds.
pub fn parse_http_date_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    let (weekday, rest) = text.split_once(", ")?;
    if !WEEKDAYS.contains(&weekday) {
        return None;
    }
    let parts: Vec<&str> = rest.split(' ').collect();
    let [day, month, year, clock, "GMT"] = parts.as_slice() else {
        return None;
    };
    if day.len() != 2 || year.len() != 4 || clock.len() != 8 {
        return None;
    }
    let day = digits(day.as_bytes())?;
    let month = MONTHS.iter().position(|m| m == month)? as u32 + 1;
    let year = i64::from(digits(year.as_bytes())?);
    let c = clock.as_bytes();
    if c[2] != b':' || c[5] != b':' {
        return None;
    }
    let hour = digits(&c[0..2])?;
    let minute = digits(&c[3..5])?;
    let second = digits(&c[6..8])?;
    civil_ms(year, month, day, hour, minute, second)
}

/// Epoch milliseconds of 2000-01-01 and 2101-01-01: the plausible range for vendor timestamps.
pub(crate) const PLAUSIBLE_MIN_MS: i64 = 946_684_800_000;
pub(crate) const PLAUSIBLE_MAX_MS: i64 = 4_133_980_800_000;

pub(crate) fn plausible_ms(ms: i64) -> bool {
    (PLAUSIBLE_MIN_MS..PLAUSIBLE_MAX_MS).contains(&ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_variants() {
        assert_eq!(parse_iso8601_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_ms("2026-11-10T19:11:22.318Z"),
            Some(1_794_337_882_318)
        );
        assert_eq!(
            parse_iso8601_ms("2026-11-11T06:59:59.589678+00:00"),
            Some(1_794_380_399_589)
        );
        assert_eq!(
            parse_iso8601_ms("2026-11-11T08:59:59+02:00"),
            Some(1_794_380_399_000)
        );
        assert_eq!(
            parse_iso8601_ms("2026-11-11T04:59:59-0200"),
            Some(1_794_380_399_000)
        );
        assert_eq!(parse_iso8601_ms("2026-11-11T06:59:59"), None);
        assert_eq!(parse_iso8601_ms("2026-02-30T00:00:00Z"), None);
        assert_eq!(parse_iso8601_ms("2026-11-11T06:59:59.Z"), None);
        assert_eq!(parse_iso8601_ms("garbage"), None);
        assert_eq!(parse_iso8601_ms(""), None);
    }

    #[test]
    fn http_dates() {
        assert_eq!(
            parse_http_date_ms("Fri, 27 Nov 2026 13:55:00 GMT"),
            Some(1_795_787_700_000)
        );
        assert_eq!(
            parse_http_date_ms("Sun, 06 Nov 1994 08:49:37 GMT"),
            Some(784_111_777_000)
        );
        assert_eq!(parse_http_date_ms("Fri, 27 Nov 2026 13:55:00 UTC"), None);
        assert_eq!(parse_http_date_ms("Sunday, 06-Nov-94 08:49:37 GMT"), None);
        assert_eq!(parse_http_date_ms("Fri, 32 Nov 2026 13:55:00 GMT"), None);
    }
}
