//! `perfcache bench`: a short closed-loop load test against a running server.
//!
//! Each connection runs on its own thread with a fixed number of requests in
//! flight and sends a new request for every reply. A stalled server lowers the
//! rate rather than raising the latency, so this is a quick check, not the
//! benchmark of record.

use std::collections::HashMap;
use std::io::{self, Write as _};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use hdrhistogram::Histogram;
use perfcache_core::protocol::{Frame, Status};

use crate::Failure;
use crate::args::{Args, Command, Flag, SERVER, TIMEOUT};
use crate::client::Connection;

const CONNECTIONS: Flag = Flag {
    name: "connections",
    value: "N",
    env: "",
    help: "connections, each on its own thread [4]",
};
const PIPELINE: Flag = Flag {
    name: "pipeline",
    value: "N",
    env: "",
    help: "requests in flight per connection [16]",
};
const DURATION: Flag = Flag {
    name: "duration",
    value: "DURATION",
    env: "",
    help: "how long to send requests [5s]",
};
const KEYS: Flag = Flag {
    name: "keys",
    value: "N",
    env: "",
    help: "distinct keys, read and written uniformly at random [10000]",
};
const VALUE_SIZE: Flag = Flag {
    name: "value-size",
    value: "BYTES",
    env: "",
    help: "bytes per value, e.g. 100 or 4Ki [100]",
};
const READS: Flag = Flag {
    name: "reads",
    value: "PERCENT",
    env: "",
    help: "share of requests that are reads [90]",
};

pub(crate) const COMMAND: Command = Command {
    name: "bench",
    args: &[],
    about: "Write every key once, then load the server with reads and writes and report the rate and latency",
    flags: &[
        &SERVER,
        &TIMEOUT,
        &CONNECTIONS,
        &PIPELINE,
        &DURATION,
        &KEYS,
        &VALUE_SIZE,
        &READS,
    ],
    run,
};

#[derive(Debug)]
struct Settings {
    server: String,
    timeout: Duration,
    connections: u64,
    pipeline: u64,
    duration: Duration,
    keys: u64,
    value_size: u64,
    reads: u64,
}

impl Settings {
    fn new(args: &Args) -> Result<Self, Failure> {
        Ok(Self {
            server: args.server()?,
            timeout: args.timeout()?,
            connections: args.count(CONNECTIONS.name, 4, 1..=1024)?,
            pipeline: args.count(PIPELINE.name, 16, 1..=1024)?,
            duration: args
                .duration(DURATION.name)?
                .unwrap_or(Duration::from_secs(5)),
            keys: args.count(KEYS.name, 10_000, 1..=100_000_000)?,
            value_size: args.bytes(VALUE_SIZE.name, 100, 0..=1 << 30)?,
            reads: args.count(READS.name, 90, 0..=100)?,
        })
    }
}

/// What one connection saw.
struct Tally {
    requests: u64,
    failed: u64,
    reads: u64,
    hits: u64,
    latency: Histogram<u64>,
}

impl Tally {
    fn new() -> Result<Self, Failure> {
        Ok(Self {
            requests: 0,
            failed: 0,
            reads: 0,
            hits: 0,
            latency: Histogram::new_with_bounds(1, 60_000_000_000, 3)
                .map_err(|e| Failure::Failed(e.to_string()))?,
        })
    }

    fn record(&mut self, sent: Instant, read: bool, frame: &Frame) {
        self.requests += 1;
        self.latency
            .saturating_record(u64::try_from(sent.elapsed().as_nanos()).unwrap_or(u64::MAX));
        match frame {
            Frame::Reply(reply) if read => {
                self.reads += 1;
                self.hits += u64::from(reply.status == Status::Ok);
            }
            Frame::Reply(_) => {}
            _ => self.failed += 1,
        }
    }

    fn add(&mut self, other: &Self) -> Result<(), Failure> {
        self.requests += other.requests;
        self.failed += other.failed;
        self.reads += other.reads;
        self.hits += other.hits;
        self.latency
            .add(&other.latency)
            .map_err(|e| Failure::Failed(e.to_string()))
    }
}

/// A small, fast pseudo-random generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n
    }
}

fn key(n: u64) -> Vec<u8> {
    format!("bench:{n}").into_bytes()
}

fn run(args: &Args) -> Result<(), Failure> {
    let settings = Settings::new(args)?;
    let mut connections = (0..settings.connections)
        .map(|_| Connection::open(&settings.server, settings.timeout))
        .collect::<Result<Vec<_>, _>>()?;
    let max_value = connections.first().map_or(0, |c| u64::from(c.max_value));
    if settings.value_size > max_value {
        return Err(Failure::Failed(format!(
            "--value-size {} exceeds the largest value {} accepts, {max_value} bytes",
            settings.value_size, settings.server
        )));
    }
    let value = vec![b'v'; usize::try_from(settings.value_size).unwrap_or(usize::MAX)];
    if let Some(first) = connections.first_mut() {
        prefill(first, &settings, &value)?;
    }

    let stop = AtomicBool::new(false);
    let started = Instant::now();
    let deadline = started + settings.duration;
    let tallies: Vec<Result<Tally, Failure>> = thread::scope(|scope| {
        let workers: Vec<_> = connections
            .into_iter()
            .zip(1..)
            .map(|(conn, seed)| {
                let (settings, value, stop) = (&settings, &value, &stop);
                scope.spawn(move || {
                    let tally = load(conn, seed, settings, value, deadline, stop);
                    if tally.is_err() {
                        stop.store(true, Ordering::Relaxed);
                    }
                    tally
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    let elapsed = started.elapsed();
    let mut total = Tally::new()?;
    for tally in tallies {
        total.add(&tally?)?;
    }
    report(&settings, &total, elapsed)
        .map_err(|e| Failure::Failed(format!("cannot write to standard output: {e}")))?;
    if total.failed > 0 {
        return Err(Failure::Failed(format!("{} requests failed", total.failed)));
    }
    Ok(())
}

/// Writes every key once, `pipeline` requests at a time, so reads find a value.
fn prefill(conn: &mut Connection, settings: &Settings, value: &[u8]) -> Result<(), Failure> {
    let mut out = Vec::new();
    let mut next = 0;
    while next < settings.keys {
        out.clear();
        let batch = settings.pipeline.min(settings.keys - next);
        for n in next..next + batch {
            let frame = Frame::Set {
                key: key(n),
                value: value.to_vec(),
                ttl_ms: 0,
            };
            conn.request(&frame, &mut out)?;
        }
        conn.write(&out)?;
        for _ in 0..batch {
            let frame = conn.recv()?.frame;
            if !matches!(frame, Frame::Reply(_)) {
                return Err(conn.refused(frame));
            }
        }
        next += batch;
    }
    Ok(())
}

/// Keeps `pipeline` requests in flight on one connection until the deadline,
/// then waits for the replies still due.
fn load(
    mut conn: Connection,
    seed: u64,
    settings: &Settings,
    value: &[u8],
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<Tally, Failure> {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut tally = Tally::new()?;
    let mut in_flight: HashMap<u32, (Instant, bool)> = HashMap::new();
    let mut out = Vec::new();
    let mut due = settings.pipeline;
    loop {
        if !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
            out.clear();
            for _ in 0..due {
                let read = rng.below(100) < settings.reads;
                let key = key(rng.below(settings.keys));
                let frame = if read {
                    Frame::Get { key }
                } else {
                    Frame::Set {
                        key,
                        value: value.to_vec(),
                        ttl_ms: 0,
                    }
                };
                let id = conn.request(&frame, &mut out)?;
                in_flight.insert(id, (Instant::now(), read));
            }
            conn.write(&out)?;
        }
        if in_flight.is_empty() {
            return Ok(tally);
        }
        due = 0;
        let mut next = Some(conn.recv()?);
        while let Some(decoded) = next {
            let Some((sent, read)) = in_flight.remove(&decoded.request_id) else {
                return Err(conn.refused(decoded.frame));
            };
            tally.record(sent, read, &decoded.frame);
            due += 1;
            next = conn.try_next()?;
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "counts for display only")]
fn report(settings: &Settings, total: &Tally, elapsed: Duration) -> io::Result<()> {
    let seconds = elapsed.as_secs_f64();
    let rate = total.requests as f64 / seconds;
    let hits = if total.reads == 0 {
        "no reads".to_owned()
    } else {
        format!("{:.2}%", total.hits as f64 * 100.0 / total.reads as f64)
    };
    let us = |quantile: f64| {
        Duration::from_nanos(total.latency.value_at_quantile(quantile)).as_secs_f64() * 1e6
    };
    let max = Duration::from_nanos(total.latency.max()).as_secs_f64() * 1e6;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "target     {}", settings.server)?;
    writeln!(
        stdout,
        "load       {} connections with {} requests in flight each for {:?}, {} keys, {}-byte values, {}% reads",
        settings.connections,
        settings.pipeline,
        settings.duration,
        settings.keys,
        settings.value_size,
        settings.reads
    )?;
    writeln!(
        stdout,
        "requests   {} in {seconds:.2} s, {rate:.0}/s, {} failed",
        total.requests, total.failed
    )?;
    writeln!(stdout, "read hits  {hits}")?;
    writeln!(
        stdout,
        "latency    p50 {:.1} µs, p99 {:.1} µs, p999 {:.1} µs, max {max:.1} µs",
        us(0.5),
        us(0.99),
        us(0.999)
    )?;
    writeln!(
        stdout,
        "(closed loop: a stalled server lowers the rate rather than raising the latency)"
    )
}
