//! A raw protocol client and test settings, shared with the `perfcache-cli` scenario tests.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]
#![allow(dead_code)]

use std::net::SocketAddr;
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
