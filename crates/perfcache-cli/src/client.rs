//! A blocking connection to the server, for one request at a time or pipelined,
//! and a one-shot HTTP request for the metrics.

use std::io::{self, Read as _, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::time::Duration;

use perfcache_core::protocol::{self, DEFAULT_MAX_FRAME, Decoded, Frame, PROTOCOL_VERSION, Reply};

use crate::Failure;

const READ_CHUNK: usize = 64 * 1024;

/// One connection after the handshake, without invalidations.
#[derive(Debug)]
pub(crate) struct Connection {
    stream: TcpStream,
    buffer: Vec<u8>,
    next_id: u32,
    addr: String,
    /// The server's largest accepted value.
    pub(crate) max_value: u32,
    /// The server's largest frame, which bounds its replies too.
    max_frame: u32,
}

impl Connection {
    /// Connects and completes the handshake.
    pub(crate) fn open(addr: &str, timeout: Duration) -> Result<Self, Failure> {
        let mut conn = Self {
            stream: connect(addr, timeout)?,
            buffer: Vec::new(),
            next_id: 1,
            addr: addr.to_owned(),
            max_value: 0,
            max_frame: DEFAULT_MAX_FRAME,
        };
        let hello = Frame::Hello {
            version: PROTOCOL_VERSION,
            wants_invalidations: false,
        };
        let mut out = Vec::new();
        conn.request(&hello, &mut out)?;
        conn.write(&out)?;
        match conn.recv()?.frame {
            Frame::Welcome(welcome) => {
                conn.max_value = welcome.max_value;
                conn.max_frame = welcome.max_frame;
            }
            other => return Err(conn.refused(other)),
        }
        Ok(conn)
    }

    /// Encodes a request into `out` and returns its id.
    pub(crate) fn request(&mut self, frame: &Frame, out: &mut Vec<u8>) -> Result<u32, Failure> {
        let id = self.next_id;
        // Request id 0 is reserved for pushed frames.
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        protocol::encode(id, frame, out).map_err(|e| Failure::Usage(e.to_string()))?;
        Ok(id)
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.stream.write_all(bytes).map_err(|e| self.lost(&e))
    }

    /// Returns the next frame already received, without waiting.
    pub(crate) fn try_next(&mut self) -> Result<Option<Decoded>, Failure> {
        let decoded = protocol::decode(&self.buffer, self.max_frame)
            .map_err(|e| Failure::Failed(format!("bad frame from {}: {e}", self.addr)))?;
        if let Some(decoded) = &decoded {
            self.buffer.drain(..decoded.len);
        }
        Ok(decoded)
    }

    /// Waits for the next frame.
    pub(crate) fn recv(&mut self) -> Result<Decoded, Failure> {
        loop {
            if let Some(decoded) = self.try_next()? {
                return Ok(decoded);
            }
            let start = self.buffer.len();
            self.buffer.resize(start + READ_CHUNK, 0);
            let read = self.stream.read(&mut self.buffer[start..]);
            self.buffer.truncate(start + *read.as_ref().unwrap_or(&0));
            match read {
                Ok(0) => {
                    return Err(Failure::Failed(format!(
                        "connection to {} closed by the server",
                        self.addr
                    )));
                }
                Ok(_) => {}
                Err(e) => return Err(self.lost(&e)),
            }
        }
    }

    /// Sends one request and returns its reply.
    pub(crate) fn call(&mut self, frame: &Frame) -> Result<Reply, Failure> {
        let mut out = Vec::new();
        let id = self.request(frame, &mut out)?;
        self.write(&out)?;
        match self.recv()? {
            Decoded {
                request_id,
                frame: Frame::Reply(reply),
                ..
            } if request_id == id => Ok(reply),
            other => Err(self.refused(other.frame)),
        }
    }

    /// The failure for an error frame or a frame that does not answer the request.
    pub(crate) fn refused(&self, frame: Frame) -> Failure {
        match frame {
            Frame::Error { message, .. } => {
                Failure::Failed(format!("{} refused the request: {message}", self.addr))
            }
            other => Failure::Failed(format!("unexpected frame from {}: {other:?}", self.addr)),
        }
    }

    fn lost(&self, error: &io::Error) -> Failure {
        lost(&self.addr, error)
    }
}

/// Sends `GET path` over HTTP/1.1 and returns the body of a 200 response.
pub(crate) fn http_get(addr: &str, path: &str, timeout: Duration) -> Result<String, Failure> {
    let mut stream = connect(addr, timeout)?;
    let mut response = Vec::new();
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes(),
        )
        .and_then(|()| stream.read_to_end(&mut response))
        .map_err(|e| lost(addr, &e))?;
    let response = String::from_utf8_lossy(&response);
    let (head, body) = response.split_once("\r\n\r\n").unwrap_or((&response, ""));
    let status = head.lines().next().unwrap_or_default();
    if status.split(' ').nth(1) == Some("200") {
        Ok(body.to_owned())
    } else {
        Err(Failure::Failed(format!(
            "{addr} answered {path} with {status:?}"
        )))
    }
}

/// Connects to the first address `addr` resolves to that accepts, with timeouts set.
fn connect(addr: &str, timeout: Duration) -> Result<TcpStream, Failure> {
    let unreachable = |e: &io::Error| Failure::Failed(format!("cannot reach {addr}: {e}"));
    let mut last = io::Error::new(io::ErrorKind::NotFound, "the name resolves to no address");
    for resolved in addr.to_socket_addrs().map_err(|e| unreachable(&e))? {
        match TcpStream::connect_timeout(&resolved, timeout) {
            Ok(stream) => {
                stream
                    .set_nodelay(true)
                    .and_then(|()| stream.set_read_timeout(Some(timeout)))
                    .and_then(|()| stream.set_write_timeout(Some(timeout)))
                    .map_err(|e| unreachable(&e))?;
                return Ok(stream);
            }
            Err(e) => last = e,
        }
    }
    Err(unreachable(&last))
}

fn lost(addr: &str, error: &io::Error) -> Failure {
    match error.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            Failure::Failed(format!("no answer from {addr} within the timeout"))
        }
        _ => Failure::Failed(format!("connection to {addr} lost: {error}")),
    }
}
