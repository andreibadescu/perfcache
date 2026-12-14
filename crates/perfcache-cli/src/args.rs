//! Options and arguments of the client subcommands, from flags and environment variables.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use perfcache_core::protocol::MAX_KEY_LEN;
use perfcache_server::config::{parse_bytes, parse_duration};

use crate::Failure;

/// One option of a subcommand.
#[derive(Debug)]
pub(crate) struct Flag {
    pub(crate) name: &'static str,
    pub(crate) value: &'static str,
    /// The environment variable that sets it, or `""`.
    pub(crate) env: &'static str,
    pub(crate) help: &'static str,
}

pub(crate) const SERVER: Flag = Flag {
    name: "server",
    value: "ADDR",
    env: "PERFCACHE_SERVER",
    help: "server address [127.0.0.1:7470]",
};
pub(crate) const HTTP: Flag = Flag {
    name: "http",
    value: "ADDR",
    env: "PERFCACHE_HTTP",
    help: "health and metrics address [the server's host, port 7471]",
};
pub(crate) const TIMEOUT: Flag = Flag {
    name: "timeout",
    value: "DURATION",
    env: "PERFCACHE_TIMEOUT",
    help: "limit for connecting and for each reply [1s]",
};

const DEFAULT_SERVER: &str = "127.0.0.1:7470";
const DEFAULT_HTTP_PORT: u16 = 7471;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(1);

/// A client subcommand.
#[derive(Debug)]
pub(crate) struct Command {
    pub(crate) name: &'static str,
    /// Positional arguments in order. Optional ones are in brackets.
    pub(crate) args: &'static [&'static str],
    pub(crate) about: &'static str,
    pub(crate) flags: &'static [&'static Flag],
    pub(crate) run: fn(&Args) -> Result<(), Failure>,
}

/// The parsed command line of one subcommand.
#[derive(Debug)]
pub(crate) struct Args {
    pub(crate) positional: Vec<String>,
    /// Each option's value and where it came from: the flag or its variable.
    values: HashMap<&'static str, (String, String)>,
}

impl Command {
    /// Reads options from environment variables, then flags, which take precedence.
    /// Returns `Ok(None)` for `--help`.
    pub(crate) fn parse(
        &self,
        args: impl IntoIterator<Item = String>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Args>, Failure> {
        let mut values = HashMap::new();
        for flag in self.flags {
            if let Some(value) = (!flag.env.is_empty()).then(|| env(flag.env)).flatten() {
                values.insert(flag.name, (flag.env.to_owned(), value));
            }
        }
        let mut positional = Vec::new();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == "--" {
                positional.extend(args.by_ref());
            } else if arg == "--help" || arg == "-h" {
                return Ok(None);
            } else if let Some(option) = arg.strip_prefix("--") {
                let (name, value) = match option.split_once('=') {
                    Some((name, value)) => (name, Some(value.to_owned())),
                    None => (option, args.next().filter(|v| !v.starts_with("--"))),
                };
                let flag =
                    self.flags.iter().find(|f| f.name == name).ok_or_else(|| {
                        usage(format!("unknown option --{name} for {}", self.name))
                    })?;
                let value = value.ok_or_else(|| usage(format!("--{name} needs a value")))?;
                values.insert(flag.name, (format!("--{name}"), value));
            } else {
                positional.push(arg);
            }
        }
        let required = self.args.iter().filter(|a| !a.starts_with('[')).count();
        if let Some(missing) = self
            .args
            .get(positional.len())
            .filter(|_| positional.len() < required)
        {
            return Err(usage(format!("missing {missing}")));
        }
        if let Some(extra) = positional.get(self.args.len()) {
            return Err(usage(format!("unexpected argument {extra:?}")));
        }
        if self.args.first() == Some(&"KEY") && positional[0].len() > MAX_KEY_LEN {
            return Err(usage(format!("KEY is longer than {MAX_KEY_LEN} bytes")));
        }
        Ok(Some(Args { positional, values }))
    }

    /// Returns the `--help` text.
    pub(crate) fn usage(&self) -> String {
        let args = self.args.join(" ");
        let mut text = format!(
            "Usage: perfcache {} [OPTIONS] {args}\n\n{}.\n\nOptions:\n",
            self.name, self.about
        );
        for flag in self.flags {
            let name = format!("--{} {}", flag.name, flag.value);
            let _ = writeln!(text, "  {name:<22} {:<20} {}", flag.env, flag.help);
        }
        text
    }
}

impl Args {
    /// The server's address as `HOST:PORT`.
    pub(crate) fn server(&self) -> Result<String, Failure> {
        let (source, value) = self.get(SERVER.name).unwrap_or(("default", DEFAULT_SERVER));
        address(source, value).map(|_| value.to_owned())
    }

    /// The health and metrics address: `--http`, or else the server's host on port 7471.
    pub(crate) fn http(&self) -> Result<String, Failure> {
        let server = self.server()?;
        match self.get(HTTP.name) {
            Some((source, value)) => address(source, value).map(|_| value.to_owned()),
            None => Ok(format!(
                "{}:{DEFAULT_HTTP_PORT}",
                address("--server", &server)?
            )),
        }
    }

    /// The limit for connecting and for each reply.
    pub(crate) fn timeout(&self) -> Result<Duration, Failure> {
        Ok(self.duration(TIMEOUT.name)?.unwrap_or(DEFAULT_TIMEOUT))
    }

    /// A duration option greater than zero, if given.
    pub(crate) fn duration(&self, name: &str) -> Result<Option<Duration>, Failure> {
        self.get(name)
            .map(|(source, value)| {
                parse_duration(value)
                    .and_then(|d| {
                        if d.is_zero() {
                            Err("must be greater than 0".to_owned())
                        } else {
                            Ok(d)
                        }
                    })
                    .map_err(|reason| invalid(source, value, &reason))
            })
            .transpose()
    }

    /// A duration option that a deadline can be counted from: greater than zero and
    /// short enough to add to the current time.
    pub(crate) fn span(&self, name: &str) -> Result<Option<Duration>, Failure> {
        let span = self.duration(name)?;
        if let (Some(span), Some((source, value))) = (span, self.get(name))
            && Instant::now().checked_add(span).is_none()
        {
            return Err(invalid(source, value, "is too long"));
        }
        Ok(span)
    }

    /// A count option within `range`, or `default`.
    pub(crate) fn count(
        &self,
        name: &str,
        default: u64,
        range: RangeInclusive<u64>,
    ) -> Result<u64, Failure> {
        self.number(name, default, range, |v| {
            v.parse().map_err(|_| format!("{v:?} is not a count"))
        })
    }

    /// A size option such as `64Ki` within `range`, or `default`.
    pub(crate) fn bytes(
        &self,
        name: &str,
        default: u64,
        range: RangeInclusive<u64>,
    ) -> Result<u64, Failure> {
        self.number(name, default, range, parse_bytes)
    }

    fn number(
        &self,
        name: &str,
        default: u64,
        range: RangeInclusive<u64>,
        parse: impl Fn(&str) -> Result<u64, String>,
    ) -> Result<u64, Failure> {
        let Some((source, value)) = self.get(name) else {
            return Ok(default);
        };
        let number = parse(value).map_err(|reason| invalid(source, value, &reason))?;
        if range.contains(&number) {
            Ok(number)
        } else {
            Err(invalid(
                source,
                value,
                &format!("must be between {} and {}", range.start(), range.end()),
            ))
        }
    }

    fn get(&self, name: &str) -> Option<(&str, &str)> {
        self.values
            .get(name)
            .map(|(source, value)| (source.as_str(), value.as_str()))
    }
}

/// Checks `HOST:PORT` and returns the host.
fn address<'a>(source: &str, value: &'a str) -> Result<&'a str, Failure> {
    match value.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && port.parse::<u16>().is_ok() => Ok(host),
        _ => Err(invalid(source, value, "expected HOST:PORT")),
    }
}

fn invalid(source: &str, value: &str, reason: &str) -> Failure {
    usage(format!("invalid {source} {value:?}: {reason}"))
}

fn usage(message: String) -> Failure {
    Failure::Usage(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST: Command = Command {
        name: "test",
        args: &["KEY", "[VALUE]"],
        about: "A test",
        flags: &[&SERVER, &HTTP, &TIMEOUT],
        run: |_| Ok(()),
    };

    fn parse(args: &[&str], env: &[(&str, &str)]) -> Result<Option<Args>, Failure> {
        TEST.parse(args.iter().map(|a| (*a).to_owned()), |name| {
            env.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn http_defaults_to_the_servers_host() {
        let args = parse(&["k", "--server", "[::1]:9000"], &[])
            .unwrap()
            .unwrap();
        assert_eq!(args.http().unwrap(), "[::1]:7471");
        let args = parse(&["k"], &[("PERFCACHE_HTTP", "example.com:80")])
            .unwrap()
            .unwrap();
        assert_eq!(args.http().unwrap(), "example.com:80");
        assert_eq!(args.server().unwrap(), DEFAULT_SERVER);
    }

    #[test]
    fn flags_win_over_variables_and_errors_name_the_source() {
        let args = parse(&["--timeout=2s", "k", "v"], &[("PERFCACHE_TIMEOUT", "5s")])
            .unwrap()
            .unwrap();
        assert_eq!(args.timeout().unwrap(), Duration::from_secs(2));
        assert_eq!(args.positional, ["k", "v"]);
        let args = parse(&["k"], &[("PERFCACHE_TIMEOUT", "never")])
            .unwrap()
            .unwrap();
        let Err(Failure::Usage(message)) = args.timeout() else {
            panic!()
        };
        assert!(message.contains("PERFCACHE_TIMEOUT"), "{message}");
        assert!(parse(&["k", "--help"], &[]).unwrap().is_none());
        let long = "k".repeat(MAX_KEY_LEN + 1);
        assert!(matches!(
            parse(&[long.as_str()], &[]),
            Err(Failure::Usage(_))
        ));
    }
}
