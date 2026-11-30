//! `Retry-After` HTTP header parsing and provider request-id extraction.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::header::{HeaderMap, RETRY_AFTER};
use tokio::time::Instant;

/// Parsed `Retry-After` advice captured on receipt so later body reads do not
/// restart the timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetryAfter {
    delay: Duration,
    deadline: Option<Instant>,
}

impl RetryAfter {
    /// Parse a `Retry-After` header value in either delta-seconds (`"12"`) or
    /// IMF-fixdate (`"Wed, 21 Oct 2015 07:28:00 GMT"`) format.
    pub fn parse(header_value: &str) -> Option<Self> {
        Self::parse_at(header_value, SystemTime::now(), Instant::now())
    }

    /// Extract and parse the `Retry-After` header from a response [`HeaderMap`].
    pub fn from_headers(headers: &HeaderMap) -> Option<Self> {
        let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
        Self::parse(value)
    }

    pub fn delay(&self) -> Duration {
        self.delay
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn parse_at(header_value: &str, now_wall: SystemTime, now_mono: Instant) -> Option<Self> {
        let value = header_value.trim();
        if value.is_empty() {
            return None;
        }
        let delay = if value.bytes().all(|b| b.is_ascii_digit()) {
            Duration::from_secs(value.parse::<u64>().ok()?)
        } else {
            let target = parse_imf_fixdate(value)?;
            target.duration_since(now_wall).unwrap_or(Duration::ZERO)
        };
        Some(Self {
            delay,
            deadline: now_mono.checked_add(delay),
        })
    }
}

/// Extract a provider request correlation ID from standard response headers.
pub fn extract_request_id(headers: &HeaderMap) -> Option<String> {
    for name in [
        "x-request-id",
        "request-id",
        "openai-request-id",
        "anthropic-request-id",
        "x-amzn-requestid",
    ] {
        if let Some(value) = headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            return Some(value.to_string());
        }
    }
    None
}

/// Parse RFC 9110 IMF-fixdate: `Sun, 06 Nov 1994 08:49:37 GMT`.
fn parse_imf_fixdate(input: &str) -> Option<SystemTime> {
    let rest = input.split_once(',')?.1.trim();
    let mut parts = rest.split_ascii_whitespace();
    let day: u32 = parts.next()?.parse().ok()?;
    let month = parse_month(parts.next()?)?;
    let year: i64 = parts.next()?.parse().ok()?;
    let time_str = parts.next()?;
    let tz = parts.next()?;
    if parts.next().is_some() || !tz.eq_ignore_ascii_case("GMT") {
        return None;
    }

    let mut tparts = time_str.split(':');
    let hour: u64 = tparts.next()?.parse().ok()?;
    let minute: u64 = tparts.next()?.parse().ok()?;
    let second: u64 = tparts.next()?.parse().ok()?;
    if tparts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    if !(1..=31).contains(&day) || year < 1970 {
        return None;
    }

    let days = days_from_civil(year, month, day)?;
    let secs = (days as u64)
        .checked_mul(86_400)?
        .checked_add(hour * 3_600 + minute * 60 + second)?;
    UNIX_EPOCH.checked_add(Duration::from_secs(secs))
}

fn parse_month(month: &str) -> Option<u32> {
    match month {
        "Jan" => Some(1),
        "Feb" => Some(2),
        "Mar" => Some(3),
        "Apr" => Some(4),
        "May" => Some(5),
        "Jun" => Some(6),
        "Jul" => Some(7),
        "Aug" => Some(8),
        "Sep" => Some(9),
        "Oct" => Some(10),
        "Nov" => Some(11),
        "Dec" => Some(12),
        _ => None,
    }
}

/// Howard Hinnant's civil-to-days algorithm relative to 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    (days >= 0).then_some(days)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_delta_seconds_and_http_date() {
        let delta = RetryAfter::parse("7").unwrap();
        assert_eq!(delta.delay(), Duration::from_secs(7));
        assert!(delta.deadline().is_some());

        let base_wall = UNIX_EPOCH + Duration::from_secs(1_700_000_000); // 2023-11-14 22:13:20 GMT
        let now_mono = Instant::now();
        let future =
            RetryAfter::parse_at("Tue, 14 Nov 2023 22:13:50 GMT", base_wall, now_mono).unwrap();
        assert_eq!(future.delay(), Duration::from_secs(30));

        let past =
            RetryAfter::parse_at("Tue, 14 Nov 2023 22:13:00 GMT", base_wall, now_mono).unwrap();
        assert_eq!(past.delay(), Duration::ZERO);

        assert!(RetryAfter::parse("not-a-date").is_none());
        assert!(RetryAfter::parse("").is_none());
    }
}
