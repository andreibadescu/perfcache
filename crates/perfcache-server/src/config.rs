//! Server settings from flags and environment variables, validated at start.

use std::fmt;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::time::Duration;

use perfcache_core::protocol::{DEFAULT_MAX_FRAME, HEADER_LEN, MAX_KEY_LEN};
use perfcache_core::slot::SLOTS;

use crate::log::LogFormat;
use crate::store::entry_overhead;

/// Validated server settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Address for client connections.
    pub listen: SocketAddr,
    /// Address for `/healthz`, `/readyz` and `/metrics`.
    pub http_listen: SocketAddr,
    /// Most bytes the store may allocate for its entries, hash tables and eviction bookkeeping.
    pub memory_limit: u64,
    /// Largest value a client may write.
    pub max_value_size: u32,
    /// Largest frame accepted from a client.
    pub max_frame: u32,
    /// How long to wait for in-flight requests after SIGTERM.
    pub drain_timeout: Duration,
    /// Invalidations queued per client before it gets a reset instead.
    pub invalidation_queue: usize,
    /// Lock shards of the store.
    pub shards: usize,
    /// Client connections served at once. Further connections are refused.
    pub max_connections: usize,
    /// How long a new connection may take to send `HELLO`.
    pub handshake_timeout: Duration,
    /// How log lines are written.
    pub log_format: LogFormat,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen: SocketAddr::from(([0, 0, 0, 0], 7470)),
            http_listen: SocketAddr::from(([0, 0, 0, 0], 7471)),
            memory_limit: 256 << 20,
            max_value_size: 1 << 20,
            max_frame: DEFAULT_MAX_FRAME,
            drain_timeout: Duration::from_secs(10),
            invalidation_queue: 10_000,
            shards: 64,
            max_connections: 1024,
            handshake_timeout: Duration::from_secs(10),
            log_format: LogFormat::Text,
        }
    }
}

/// A setting that is unknown, missing a value or invalid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    /// The setting's flag name, for example `memory-limit`.
    pub setting: String,
    /// What is wrong.
    pub message: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid setting {}: {}", self.setting, self.message)
    }
}

impl std::error::Error for ConfigError {}

struct Setting {
    flag: &'static str,
    env: &'static str,
    help: &'static str,
}

const SETTINGS: &[Setting] = &[
    Setting {
        flag: "listen",
        env: "PERFCACHE_LISTEN",
        help: "client address [0.0.0.0:7470]",
    },
    Setting {
        flag: "http-listen",
        env: "PERFCACHE_HTTP_LISTEN",
        help: "health and metrics address [0.0.0.0:7471]",
    },
    Setting {
        flag: "memory-limit",
        env: "PERFCACHE_MEMORY_LIMIT",
        help: "bytes of entries, e.g. 512Mi [256Mi]",
    },
    Setting {
        flag: "max-value-size",
        env: "PERFCACHE_MAX_VALUE_SIZE",
        help: "largest value [1Mi]",
    },
    Setting {
        flag: "max-frame",
        env: "PERFCACHE_MAX_FRAME",
        help: "largest client frame [8Mi]",
    },
    Setting {
        flag: "drain-timeout",
        env: "PERFCACHE_DRAIN_TIMEOUT",
        help: "wait after SIGTERM, e.g. 10s or 500ms [10s]",
    },
    Setting {
        flag: "invalidation-queue",
        env: "PERFCACHE_INVALIDATION_QUEUE",
        help: "invalidations queued per client before a reset [10000]",
    },
    Setting {
        flag: "shards",
        env: "PERFCACHE_SHARDS",
        help: "store lock shards, a power of two [64]",
    },
    Setting {
        flag: "max-connections",
        env: "PERFCACHE_MAX_CONNECTIONS",
        help: "client connections served at once [1024]",
    },
    Setting {
        flag: "handshake-timeout",
        env: "PERFCACHE_HANDSHAKE_TIMEOUT",
        help: "time a new connection has to send HELLO [10s]",
    },
    Setting {
        flag: "log-format",
        env: "PERFCACHE_LOG_FORMAT",
        help: "log lines as text or json [text]",
    },
];

impl Config {
    /// Reads settings from environment variables, then flags, which take precedence.
    /// Returns `Ok(None)` for `--help`.
    ///
    /// # Errors
    ///
    /// Fails on an unknown flag, a missing or invalid value, or settings that
    /// contradict each other. The error names the setting.
    pub fn from_sources(
        args: impl IntoIterator<Item = String>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, ConfigError> {
        let mut config = Self::default();
        for setting in SETTINGS {
            if let Some(value) = env(setting.env) {
                config.set(setting.flag, &value)?;
            }
        }
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "--help" || arg == "-h" {
                return Ok(None);
            }
            let Some(flag) = arg.strip_prefix("--") else {
                return Err(error(&arg, "expected a flag such as --memory-limit"));
            };
            let (name, value) = if let Some((name, value)) = flag.split_once('=') {
                (name.to_owned(), value.to_owned())
            } else {
                let value = args.next().ok_or_else(|| error(flag, "missing value"))?;
                (flag.to_owned(), value)
            };
            config.set(&name, &value)?;
        }
        config.validate()?;
        Ok(Some(config))
    }

    /// Returns the log format asked for by `--log-format` or its variable, valid or
    /// not yet, so that errors in the other settings are logged in that format.
    #[must_use]
    pub fn requested_log_format(
        args: &[String],
        env: impl Fn(&str) -> Option<String>,
    ) -> LogFormat {
        let mut value = env("PERFCACHE_LOG_FORMAT");
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if let Some(given) = arg.strip_prefix("--log-format=") {
                value = Some(given.to_owned());
            } else if arg == "--log-format" {
                value = args.next().cloned();
            }
        }
        if value.as_deref() == Some("json") {
            LogFormat::Json
        } else {
            LogFormat::Text
        }
    }

    /// Returns the `--help` text.
    #[must_use]
    pub fn usage() -> String {
        let mut text = String::from(
            "Usage: perfcache server [--setting value]...\n\nEach setting can also come from its environment variable.\n\n",
        );
        for s in SETTINGS {
            let _ = writeln!(text, "  --{:<20} {:<30} {}", s.flag, s.env, s.help);
        }
        text
    }

    fn set(&mut self, name: &str, value: &str) -> Result<(), ConfigError> {
        let invalid = |message: String| error(name, &message);
        match name {
            "listen" => {
                self.listen = value
                    .parse()
                    .map_err(|e| invalid(format!("{value:?}: {e}")))?;
            }
            "http-listen" => {
                self.http_listen = value
                    .parse()
                    .map_err(|e| invalid(format!("{value:?}: {e}")))?;
            }
            "memory-limit" => self.memory_limit = parse_bytes(value).map_err(invalid)?,
            "max-value-size" => {
                self.max_value_size = u32::try_from(parse_bytes(value).map_err(invalid)?)
                    .map_err(|_| invalid(format!("{value:?} exceeds 4 GiB")))?;
            }
            "max-frame" => {
                self.max_frame = u32::try_from(parse_bytes(value).map_err(invalid)?)
                    .map_err(|_| invalid(format!("{value:?} exceeds 4 GiB")))?;
            }
            "drain-timeout" => self.drain_timeout = parse_duration(value).map_err(invalid)?,
            "invalidation-queue" => {
                self.invalidation_queue = value
                    .parse()
                    .map_err(|_| invalid(format!("{value:?} is not a count")))?;
            }
            "shards" => {
                self.shards = value
                    .parse()
                    .map_err(|_| invalid(format!("{value:?} is not a count")))?;
            }
            "max-connections" => {
                self.max_connections = value
                    .parse()
                    .map_err(|_| invalid(format!("{value:?} is not a count")))?;
            }
            "log-format" => {
                self.log_format = match value {
                    "text" => LogFormat::Text,
                    "json" => LogFormat::Json,
                    _ => return Err(invalid(format!("{value:?} is not text or json"))),
                };
            }
            "handshake-timeout" => {
                self.handshake_timeout = parse_duration(value).map_err(invalid)?;
            }
            _ => return Err(error(name, "unknown setting, see --help")),
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.memory_limit == 0 {
            return Err(error("memory-limit", "must be greater than 0"));
        }
        if !self.shards.is_power_of_two() || self.shards > usize::from(SLOTS) {
            return Err(error(
                "shards",
                &format!("{} must be a power of two up to {SLOTS}", self.shards),
            ));
        }
        if !(1024..=1 << 30).contains(&self.max_frame) {
            return Err(error("max-frame", "must be between 1Ki and 1Gi"));
        }
        let largest_set =
            HEADER_LEN as u64 + 10 + MAX_KEY_LEN as u64 + u64::from(self.max_value_size);
        if self.max_value_size == 0 || largest_set > u64::from(self.max_frame) {
            return Err(error(
                "max-value-size",
                "must be greater than 0 and fit in max-frame with a 64 KiB key",
            ));
        }
        let shard_capacity = self.memory_limit / self.shards as u64;
        let largest_entry = MAX_KEY_LEN as u64 + u64::from(self.max_value_size) + entry_overhead();
        if largest_entry > shard_capacity {
            return Err(error(
                "max-value-size",
                &format!(
                    "a largest entry ({largest_entry} bytes) must fit in one shard's share of memory-limit ({shard_capacity} bytes); raise memory-limit or lower shards"
                ),
            ));
        }
        if self.invalidation_queue == 0 {
            return Err(error("invalidation-queue", "must be at least 1"));
        }
        if self.drain_timeout.is_zero() || self.drain_timeout > Duration::from_secs(3600) {
            return Err(error("drain-timeout", "must be between 1ms and 1h"));
        }
        if self.max_connections == 0 {
            return Err(error("max-connections", "must be at least 1"));
        }
        if self.handshake_timeout.is_zero() || self.handshake_timeout > Duration::from_secs(3600) {
            return Err(error("handshake-timeout", "must be between 1ms and 1h"));
        }
        if self.listen.port() != 0 && self.listen.port() == self.http_listen.port() {
            return Err(error(
                "http-listen",
                "must use a different port from listen",
            ));
        }
        Ok(())
    }
}

fn error(setting: &str, message: &str) -> ConfigError {
    ConfigError {
        setting: setting.to_owned(),
        message: message.to_owned(),
    }
}

/// Parses a size such as `1024`, `64Ki`, `512Mi` or `2Gi`.
///
/// # Errors
///
/// Returns a message for a malformed or overflowing size.
pub fn parse_bytes(value: &str) -> Result<u64, String> {
    let (digits, shift) = match value {
        v if v.ends_with("Ki") => (&v[..v.len() - 2], 10),
        v if v.ends_with("Mi") => (&v[..v.len() - 2], 20),
        v if v.ends_with("Gi") => (&v[..v.len() - 2], 30),
        v => (v, 0),
    };
    let number: u64 = digits
        .parse()
        .map_err(|_| format!("{value:?} is not a size such as 1048576 or 512Mi"))?;
    number
        .checked_mul(1 << shift)
        .ok_or_else(|| format!("{value:?} is too large"))
}

/// Parses a duration such as `500ms`, `10s` or `2m`.
///
/// # Errors
///
/// Returns a message for a malformed or overflowing duration.
pub fn parse_duration(value: &str) -> Result<Duration, String> {
    let bad = || format!("{value:?} is not a duration such as 500ms, 10s or 2m");
    let (digits, unit) = value
        .find(|c: char| !c.is_ascii_digit())
        .map(|i| value.split_at(i))
        .ok_or_else(bad)?;
    let number: u64 = digits.parse().map_err(|_| bad())?;
    match unit {
        "ms" => Ok(Duration::from_millis(number)),
        "s" => Ok(Duration::from_secs(number)),
        "m" => number
            .checked_mul(60)
            .map(Duration::from_secs)
            .ok_or_else(bad),
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str], env: &[(&str, &str)]) -> Result<Option<Config>, ConfigError> {
        let env: Vec<(String, String)> = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_sources(args.iter().map(|a| (*a).to_owned()), |name| {
            env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
        })
    }

    #[test]
    fn defaults_are_valid() {
        assert_eq!(parse(&[], &[]).unwrap(), Some(Config::default()));
    }

    #[test]
    fn flags_override_environment() {
        let config = parse(
            &["--memory-limit", "128Mi", "--drain-timeout=500ms"],
            &[("PERFCACHE_MEMORY_LIMIT", "1Gi")],
        )
        .unwrap()
        .unwrap();
        assert_eq!(config.memory_limit, 128 << 20);
        assert_eq!(config.drain_timeout, Duration::from_millis(500));
        let config = parse(&[], &[("PERFCACHE_SHARDS", "16")]).unwrap().unwrap();
        assert_eq!(config.shards, 16);
    }

    #[test]
    fn errors_name_the_setting() {
        assert_eq!(
            parse(&["--memory-limit", "lots"], &[]).unwrap_err().setting,
            "memory-limit"
        );
        assert_eq!(
            parse(&[], &[("PERFCACHE_SHARDS", "3")])
                .unwrap_err()
                .setting,
            "shards"
        );
        assert_eq!(parse(&["--bogus", "1"], &[]).unwrap_err().setting, "bogus");
        assert_eq!(parse(&["--listen"], &[]).unwrap_err().setting, "listen");
        assert_eq!(
            parse(&["--memory-limit", "1Mi"], &[]).unwrap_err().setting,
            "max-value-size"
        );
        assert_eq!(
            parse(&["--drain-timeout", "10"], &[]).unwrap_err().setting,
            "drain-timeout"
        );
        assert_eq!(
            parse(&["--http-listen", "0.0.0.0:7470"], &[])
                .unwrap_err()
                .setting,
            "http-listen"
        );
        assert_eq!(parse(&["--help"], &[]).unwrap(), None);
    }

    #[test]
    fn parses_sizes_and_durations() {
        assert_eq!(parse_bytes("1024"), Ok(1024));
        assert_eq!(parse_bytes("2Gi"), Ok(2 << 30));
        assert!(parse_bytes("-1").is_err());
        assert!(parse_bytes("99999999999Gi").is_err());
        assert_eq!(parse_duration("2m"), Ok(Duration::from_secs(120)));
        assert!(parse_duration("s").is_err());
    }
}
