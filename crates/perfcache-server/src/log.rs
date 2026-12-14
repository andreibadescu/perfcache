//! One-line log records on standard error.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Writes `<unix seconds.millis> <level> <message>` to standard error.
pub fn log(level: &str, message: &str) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    eprintln!(
        "{}.{:03} {level} {message}",
        now.as_secs(),
        now.subsec_millis()
    );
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
