//! The client subcommands: one request on one connection, or the metrics over HTTP.

use std::io::{self, Read as _, Write as _};
use std::thread;
use std::time::{Duration, Instant};

use perfcache_core::protocol::{Frame, Status};

use crate::Failure;
use crate::args::{Args, Command, Flag, HTTP, SERVER, TIMEOUT};
use crate::bench;
use crate::client::{Connection, http_get};

const TTL: Flag = Flag {
    name: "ttl",
    value: "DURATION",
    env: "",
    help: "time to live, e.g. 500ms, 10s or 2m [none]",
};

const WAIT: Flag = Flag {
    name: "wait",
    value: "DURATION",
    env: "",
    help: "retry until the server replies or this much time has passed [no retry]",
};

/// The pause between ping attempts while waiting.
const RETRY: Duration = Duration::from_millis(100);

/// Every client subcommand. `server` is dispatched separately.
pub(crate) const COMMANDS: &[Command] = &[
    Command {
        name: "get",
        args: &["KEY"],
        about: "Print a key's value to standard output, byte for byte",
        flags: &[&SERVER, &TIMEOUT],
        run: get,
    },
    Command {
        name: "set",
        args: &["KEY", "[VALUE]"],
        about: "Write a key's value, from VALUE or else standard input, and print its new version",
        flags: &[&SERVER, &TIMEOUT, &TTL],
        run: set,
    },
    Command {
        name: "del",
        args: &["KEY"],
        about: "Delete a key",
        flags: &[&SERVER, &TIMEOUT],
        run: del,
    },
    Command {
        name: "ping",
        args: &[],
        about: "Check the connection and print the round trip",
        flags: &[&SERVER, &TIMEOUT, &WAIT],
        run: ping,
    },
    Command {
        name: "stats",
        args: &[],
        about: "Print the server's metrics in the Prometheus text format, without comments",
        flags: &[&SERVER, &HTTP, &TIMEOUT],
        run: stats,
    },
    bench::COMMAND,
];

fn get(args: &Args) -> Result<(), Failure> {
    let key = args.positional[0].as_bytes().to_vec();
    let reply = Connection::open(&args.server()?, args.timeout()?)?.call(&Frame::Get { key })?;
    if reply.status == Status::NotFound {
        return Err(Failure::NotFound);
    }
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(&reply.value)
        .and_then(|()| stdout.flush())
        .map_err(|e| output(&e))
}

fn set(args: &Args) -> Result<(), Failure> {
    let (server, timeout) = (args.server()?, args.timeout()?);
    let ttl_ms = args
        .duration(TTL.name)?
        .map_or(0, |ttl| u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX));
    let mut value = Vec::new();
    if let Some(given) = args.positional.get(1) {
        value.extend_from_slice(given.as_bytes());
    } else {
        io::stdin().read_to_end(&mut value).map_err(|e| {
            Failure::Failed(format!("cannot read the value from standard input: {e}"))
        })?;
    }
    let mut conn = Connection::open(&server, timeout)?;
    // A frame over the server's limit would close the connection before its error arrived.
    if value.len() > conn.max_value as usize {
        return Err(Failure::Failed(format!(
            "value of {} bytes exceeds the maximum of {} that {server} accepts",
            value.len(),
            conn.max_value
        )));
    }
    let key = args.positional[0].as_bytes().to_vec();
    let reply = conn.call(&Frame::Set { key, value, ttl_ms })?;
    writeln!(io::stdout(), "{}", reply.version).map_err(|e| output(&e))
}

fn del(args: &Args) -> Result<(), Failure> {
    let key = args.positional[0].as_bytes().to_vec();
    let reply = Connection::open(&args.server()?, args.timeout()?)?.call(&Frame::Del { key })?;
    if reply.status == Status::NotFound {
        return Err(Failure::NotFound);
    }
    Ok(())
}

fn ping(args: &Args) -> Result<(), Failure> {
    let (server, timeout) = (args.server()?, args.timeout()?);
    let deadline = args.duration(WAIT.name)?.map(|wait| Instant::now() + wait);
    let millis = loop {
        match ping_once(&server, timeout) {
            Ok(millis) => break millis,
            // Until the deadline, then one last attempt at it.
            Err(Failure::Failed(reason)) => match deadline {
                Some(d) if Instant::now() < d => {
                    thread::sleep(RETRY.min(d.saturating_duration_since(Instant::now())));
                }
                _ => return Err(Failure::Failed(reason)),
            },
            Err(failure) => return Err(failure),
        }
    };
    writeln!(io::stdout(), "reply from {server} in {millis:.3} ms").map_err(|e| output(&e))
}

/// One connection and one ping; the round trip in milliseconds.
fn ping_once(server: &str, timeout: Duration) -> Result<f64, Failure> {
    let mut conn = Connection::open(server, timeout)?;
    let sent = Instant::now();
    conn.call(&Frame::Ping)?;
    Ok(sent.elapsed().as_secs_f64() * 1000.0)
}

fn stats(args: &Args) -> Result<(), Failure> {
    let body = http_get(&args.http()?, "/metrics", args.timeout()?)?;
    let mut stdout = io::stdout().lock();
    body.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .try_for_each(|line| writeln!(stdout, "{line}"))
        .map_err(|e| output(&e))
}

fn output(error: &io::Error) -> Failure {
    Failure::Failed(format!("cannot write to standard output: {error}"))
}
