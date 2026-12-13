//! A raw protocol client and server launchers shared by the scenario tests.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]
#![allow(dead_code)]

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use perfcache_core::protocol::{self, DEFAULT_MAX_FRAME, Decoded, Frame, PROTOCOL_VERSION};
use perfcache_server::Config;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Settings for an in-process server on free loopback ports.
pub(crate) fn config() -> Config {
    Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        http_listen: "127.0.0.1:0".parse().unwrap(),
        memory_limit: 64 << 20,
        max_value_size: 64 * 1024,
        shards: 16,
        ..Config::default()
    }
}

pub(crate) struct Raw {
    stream: TcpStream,
    buffer: Vec<u8>,
}

impl Raw {
    pub(crate) async fn connect(addr: SocketAddr) -> Self {
        let stream = TcpStream::connect(addr).await.expect("connect");
        stream.set_nodelay(true).unwrap();
        Self {
            stream,
            buffer: Vec::new(),
        }
    }

    /// Connects and completes the handshake.
    pub(crate) async fn ready(addr: SocketAddr, wants_invalidations: bool) -> Self {
        let mut raw = Self::connect(addr).await;
        raw.send(
            1,
            &Frame::Hello {
                version: PROTOCOL_VERSION,
                wants_invalidations,
            },
        )
        .await;
        let welcome = raw.recv().await.expect("welcome");
        assert!(matches!(welcome.frame, Frame::Welcome(_)), "{welcome:?}");
        raw
    }

    pub(crate) async fn send(&mut self, request_id: u32, frame: &Frame) {
        let mut bytes = Vec::new();
        protocol::encode(request_id, frame, &mut bytes).unwrap();
        self.stream.write_all(&bytes).await.unwrap();
    }

    pub(crate) async fn send_bytes(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).await.unwrap();
    }

    /// Returns the next frame, or `None` once the server closes the connection.
    pub(crate) async fn recv(&mut self) -> Option<Decoded> {
        loop {
            if let Some(decoded) =
                protocol::decode(&self.buffer, DEFAULT_MAX_FRAME).expect("valid frame")
            {
                self.buffer.drain(..decoded.len);
                return Some(decoded);
            }
            self.buffer.reserve(64 * 1024);
            let read = self.stream.read_buf(&mut self.buffer);
            match tokio::time::timeout(Duration::from_secs(10), read).await {
                Ok(Ok(0) | Err(_)) => return None,
                Ok(Ok(_)) => {}
                Err(elapsed) => panic!("no frame within 10 s: {elapsed}"),
            }
        }
    }

    /// Sends a request and returns its reply frame.
    pub(crate) async fn call(&mut self, request_id: u32, frame: &Frame) -> Frame {
        self.send(request_id, frame).await;
        let decoded = self.recv().await.expect("reply");
        assert_eq!(decoded.request_id, request_id);
        decoded.frame
    }
}

pub(crate) async fn http_get(addr: SocketAddr, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(format!("GET {path} HTTP/1.1\r\nHost: test\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();
    let status = response[9..12].parse().unwrap();
    let body = response
        .split_once("\r\n\r\n")
        .map_or_default(|(_, b)| b.to_owned());
    (status, body)
}

/// Reads one metric's value from a `/metrics` body.
pub(crate) fn metric(body: &str, name: &str) -> u64 {
    body.lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(' ')?.parse().ok())
        .unwrap_or_else(|| panic!("no metric {name}"))
}

/// A server process whose standard error lines arrive on a channel.
pub(crate) struct Process {
    pub child: Child,
    pub addr: SocketAddr,
    pub http_addr: SocketAddr,
    pub log: mpsc::Receiver<String>,
}

impl Process {
    pub(crate) fn start(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_perfcache-server"))
            .args(["--listen", "127.0.0.1:0", "--http-listen", "127.0.0.1:0"])
            .args(args)
            .stderr(Stdio::piped())
            .spawn()
            .expect("start perfcache-server");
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
            .filter_map(|word| word.trim_end_matches(',').parse().ok())
            .collect();
        let [addr, http_addr] = addresses[..] else {
            panic!("no addresses in {first:?}")
        };
        process.addr = addr;
        process.http_addr = http_addr;
        process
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
