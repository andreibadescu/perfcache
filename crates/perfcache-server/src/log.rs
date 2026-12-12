//! One-line log records on standard error.

use std::time::{SystemTime, UNIX_EPOCH};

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
