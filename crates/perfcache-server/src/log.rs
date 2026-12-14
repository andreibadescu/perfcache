//! One-line log records on standard error, as text or JSON.

use std::fmt::Write as _;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How log lines are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogFormat {
    /// `<unix seconds.millis> <level> <message>`.
    #[default]
    Text,
    /// `{"time":"<RFC 3339 UTC>","level":"<level>","message":"<message>"}`.
    Json,
}

static FORMAT: OnceLock<LogFormat> = OnceLock::new();

/// Sets the log format for the rest of the process. Only the first call counts;
/// lines written before it are text.
pub fn set_format(format: LogFormat) {
    let _ = FORMAT.set(format);
}

/// Writes one log line to standard error in the process's format.
pub fn log(level: &str, message: &str) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    eprintln!(
        "{}",
        line(
            FORMAT.get().copied().unwrap_or_default(),
            now,
            level,
            message
        )
    );
}

fn line(format: LogFormat, now: Duration, level: &str, message: &str) -> String {
    match format {
        LogFormat::Text => format!(
            "{}.{:03} {level} {message}",
            now.as_secs(),
            now.subsec_millis()
        ),
        LogFormat::Json => format!(
            r#"{{"time":"{}","level":"{}","message":"{}"}}"#,
            rfc3339(now),
            escape(level),
            escape(message)
        ),
    }
}

/// Formats a time since the Unix epoch as `YYYY-MM-DDTHH:MM:SS.mmmZ`.
fn rfc3339(since_epoch: Duration) -> String {
    let secs = since_epoch.as_secs();
    let (days, of_day) = (secs / 86_400, secs % 86_400);
    // Days to a civil date in the proleptic Gregorian calendar, after Howard
    // Hinnant's days_from_civil inverse, with eras of 400 years from 0000-03-01.
    let z = days + 719_468;
    let (era, of_era) = (z / 146_097, z % 146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3_600,
        of_day / 60 % 60,
        of_day % 60,
        since_epoch.subsec_millis()
    )
}

/// Escapes a string for a JSON string literal.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

/// Lets one line through per second and counts the lines it holds back.
#[derive(Debug, Default)]
pub(crate) struct Throttle {
    last: Option<Instant>,
    held: u64,
}

impl Throttle {
    /// Returns the number of lines held back since the last one let through, if a
    /// line may be written now.
    pub(crate) fn allow(&mut self) -> Option<u64> {
        let now = Instant::now();
        if self
            .last
            .is_some_and(|last| now - last < Duration::from_secs(1))
        {
            self.held += 1;
            return None;
        }
        self.last = Some(now);
        Some(std::mem::take(&mut self.held))
    }
}

/// Describes lines a [`Throttle`] held back, or nothing.
pub(crate) fn suppressed(held: u64) -> String {
    if held == 0 {
        String::new()
    } else {
        format!(" ({held} more like it in the last second)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_lines_have_utc_times_and_escaped_text() {
        assert_eq!(rfc3339(Duration::ZERO), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            rfc3339(Duration::from_secs(951_782_401)),
            "2000-02-29T00:00:01.000Z"
        );
        assert_eq!(
            rfc3339(Duration::from_millis(1_700_000_000_123)),
            "2023-11-14T22:13:20.123Z"
        );
        assert_eq!(
            rfc3339(Duration::from_secs(4_107_542_399)),
            "2100-02-28T23:59:59.000Z"
        );
        assert_eq!(
            line(LogFormat::Json, Duration::ZERO, "warn", "say \"hi\"\\\n"),
            r#"{"time":"1970-01-01T00:00:00.000Z","level":"warn","message":"say \"hi\"\\\u000a"}"#
        );
        assert_eq!(
            line(LogFormat::Text, Duration::from_millis(1_500), "info", "up"),
            "1.500 info up"
        );
    }
}
