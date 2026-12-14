//! Launchers for the `perfcache` binary and for servers it can talk to.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write as _};
use std::net::{SocketAddr, TcpListener};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use perfcache_server::{Config, Server};
use tokio::runtime::Runtime;

pub(crate) const BIN: &str = env!("CARGO_BIN_EXE_perfcache");

/// Runs `perfcache` with only the given `PERFCACHE_*` variables and stdin.
pub(crate) fn perfcache(args: &[&str], env: &[(&str, &str)], stdin: &[u8]) -> Output {
    let mut child = Command::new(BIN)
        .args(args)
        .env_remove("PERFCACHE_SERVER")
        .env_remove("PERFCACHE_HTTP")
        .env_remove("PERFCACHE_TIMEOUT")
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start perfcache");
    // A command that exits before reading stdin closes the pipe, which is fine.
    let _ = child.stdin.take().unwrap().write_all(stdin);
    child.wait_with_output().unwrap()
}

/// Standard output and error as text, for assertion messages.
pub(crate) fn text(output: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// A loopback address where nothing listens.
pub(crate) fn closed_port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

/// An in-process server with its own runtime.
pub(crate) struct Running {
    pub server: Server,
    pub runtime: Runtime,
}

impl Running {
    pub(crate) fn start(config: Config) -> Self {
        let runtime = Runtime::new().unwrap();
        let server = runtime.block_on(Server::start(config)).unwrap();
        Self { server, runtime }
    }

    /// The client address as `host:port`.
    pub(crate) fn addr(&self) -> String {
        self.server.addr().to_string()
    }

    /// The health and metrics address as `host:port`.
    pub(crate) fn http(&self) -> String {
        self.server.http_addr().to_string()
    }

    /// The sum of `perfcache_requests_total` over every operation.
    pub(crate) fn requests(&self) -> u64 {
        let (_, body) = self
            .runtime
            .block_on(crate::common::http_get(self.server.http_addr(), "/metrics"));
        body.lines()
            .filter(|line| line.starts_with("perfcache_requests_total{"))
            .map(|line| line.rsplit(' ').next().unwrap().parse::<u64>().unwrap())
            .sum()
    }
}

/// A server process whose standard error lines arrive on a channel.
pub(crate) struct Process {
    pub child: Child,
    pub first_line: String,
    pub addr: SocketAddr,
    pub http_addr: SocketAddr,
    pub log: mpsc::Receiver<String>,
}

impl Process {
    pub(crate) fn start(args: &[&str]) -> Self {
        let mut command = Command::new(BIN);
        command.args(["server"]);
        Self::spawn(command, args)
    }

    /// Starts the server under `sh` with at most `files` open file descriptors.
    pub(crate) fn start_with_file_limit(files: u32, args: &[&str]) -> Self {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            &format!("ulimit -n {files} && exec \"$0\" server \"$@\""),
            BIN,
        ]);
        Self::spawn(command, args)
    }

    fn spawn(mut command: Command, args: &[&str]) -> Self {
        let mut child = command
            .args(["--listen", "127.0.0.1:0", "--http-listen", "127.0.0.1:0"])
            .args(args)
            .stderr(Stdio::piped())
            .spawn()
            .expect("start perfcache server");
        let stderr = child.stderr.take().unwrap();
        let (sender, log) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut process = Self {
            child,
            first_line: String::new(),
            addr: ([0, 0, 0, 0], 0).into(),
            http_addr: ([0, 0, 0, 0], 0).into(),
            log,
        };
        // A panic from here on drops the process, which kills the child.
        let first = process
            .log
            .recv_timeout(Duration::from_secs(10))
            .expect("startup log line");
        let addresses: Vec<SocketAddr> = first
            .split_whitespace()
            .filter_map(|word| word.trim_end_matches([',', '"', '}']).parse().ok())
            .collect();
        let [addr, http_addr] = addresses[..] else {
            panic!("no addresses in {first:?}")
        };
        process.addr = addr;
        process.http_addr = http_addr;
        process.first_line = first;
        process
    }

    /// The process's resident memory in bytes, from `/proc`.
    pub(crate) fn resident_bytes(&self) -> u64 {
        self.status_bytes("VmRSS:")
    }

    /// The most memory the process has had resident, in bytes, from `/proc`.
    pub(crate) fn peak_resident_bytes(&self) -> u64 {
        self.status_bytes("VmHWM:")
    }

    fn status_bytes(&self, field: &str) -> u64 {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap();
        let kib: u64 = status
            .lines()
            .find_map(|line| line.strip_prefix(field))
            .and_then(|v| v.trim().trim_end_matches(" kB").trim().parse().ok())
            .unwrap();
        kib * 1024
    }

    /// The process's user and system CPU time, from `/proc`.
    pub(crate) fn cpu_time(&self) -> Duration {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", self.child.id())).unwrap();
        let fields: Vec<u64> = stat
            .rsplit_once(')')
            .unwrap()
            .1
            .split_whitespace()
            .map(|f| f.parse().unwrap_or(0))
            .collect();
        // utime and stime, in clock ticks of 10 ms on Linux.
        Duration::from_millis((fields[11] + fields[12]) * 10)
    }

    /// Log lines received so far.
    pub(crate) fn drain_log(&self) -> Vec<String> {
        self.log.try_iter().collect()
    }

    /// Waits for a log line containing `text`.
    pub(crate) fn expect_log(&self, text: &str) -> String {
        loop {
            let line = self
                .log
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("no log line with {text:?}"));
            if line.contains(text) {
                return line;
            }
        }
    }

    pub(crate) fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .args([&format!("-{name}"), &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
