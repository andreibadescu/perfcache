//! The connection to L2: handshake, request matching, pushed invalidations and
//! reconnecting with capped exponential backoff.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::time::{Duration, Instant};

use perfcache_core::protocol::{self, DEFAULT_MAX_FRAME, Frame, PROTOCOL_VERSION, Welcome};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, oneshot, watch};

use super::{ClientConfig, ClientError, Inner};

const READ_CHUNK: usize = 16 * 1024;
const FLUSH_BYTES: usize = 64 * 1024;

/// One established connection.
#[derive(Debug)]
pub(crate) struct Conn {
    frames: mpsc::UnboundedSender<Vec<u8>>,
    pending: Mutex<HashMap<u32, oneshot::Sender<Frame>>>,
    next_id: AtomicU32,
    /// The largest value the server accepts, from its welcome.
    max_value: u32,
}

/// The current connection, if any.
#[derive(Debug, Default)]
pub(crate) struct Link {
    current: RwLock<Option<Arc<Conn>>>,
}

impl Link {
    /// Sends a request and waits for the frame that answers it.
    pub(crate) async fn request(
        &self,
        frame: &Frame,
        timeout: Duration,
    ) -> Result<Frame, ClientError> {
        let conn = self
            .current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or(ClientError::Unavailable)?;
        // Request id 0 is reserved for pushed frames.
        let id = loop {
            let id = conn.next_id.fetch_add(1, Ordering::Relaxed);
            if id != 0 {
                break id;
            }
        };
        let mut bytes = Vec::new();
        protocol::encode(id, frame, &mut bytes).map_err(|e| ClientError::Invalid(e.to_string()))?;
        let (reply, answer) = oneshot::channel();
        conn.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, reply);
        if conn.frames.send(bytes).is_err() {
            conn.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            return Err(ClientError::Unavailable);
        }
        match tokio::time::timeout(timeout, answer).await {
            Ok(Ok(frame)) => Ok(frame),
            Ok(Err(_)) => Err(ClientError::Unavailable),
            Err(_) => {
                conn.pending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .remove(&id);
                Err(ClientError::Timeout)
            }
        }
    }

    /// The largest value the connected server accepts, if connected.
    pub(crate) fn max_value(&self) -> Option<u32> {
        self.current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|conn| conn.max_value)
    }

    fn set(&self, conn: Option<Arc<Conn>>) {
        *self.current.write().unwrap_or_else(PoisonError::into_inner) = conn;
    }
}

/// Keeps a connection open until the client is dropped.
pub(crate) async fn supervise(
    weak: Weak<Inner>,
    config: ClientConfig,
    mut stop: watch::Receiver<bool>,
) {
    let mut failures: u32 = 0;
    let mut connected_before = false;
    loop {
        let established = tokio::select! {
            established = establish(&config) => established,
            _ = stop.wait_for(|stop| *stop) => return,
        };
        match established {
            Ok((stream, leftover, welcome)) => {
                failures = 0;
                let Some(inner) = weak.upgrade() else { return };
                // Invalidations may have been missed while disconnected, including
                // before the first connection, when loads were cached with version 0.
                inner.coherence.reset(&inner.l1);
                if connected_before {
                    inner.metrics.reconnects.fetch_add(1, Ordering::Relaxed);
                }
                connected_before = true;
                let (frames, outgoing) = mpsc::unbounded_channel();
                let conn = Arc::new(Conn {
                    frames,
                    pending: Mutex::new(HashMap::new()),
                    next_id: AtomicU32::new(1),
                    max_value: welcome.max_value,
                });
                inner.link.set(Some(conn.clone()));
                inner.connected.send_replace(true);
                drop(inner);
                let (reader, writer) = stream.into_split();
                tokio::select! {
                    () = read_loop(reader, leftover, welcome.max_frame, &weak, &conn) => {}
                    () = write_loop(writer, outgoing) => {}
                    () = heartbeat(&weak, &config) => {}
                    _ = stop.wait_for(|stop| *stop) => return,
                }
                if let Some(inner) = weak.upgrade() {
                    inner.link.set(None);
                    inner.connected.send_replace(false);
                }
                // Dropping the senders fails every request still waiting.
                conn.pending
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clear();
            }
            Err(_) => failures = failures.saturating_add(1),
        }
        tokio::select! {
            () = tokio::time::sleep(backoff(failures, &config)) => {}
            _ = stop.wait_for(|stop| *stop) => return,
        }
    }
}

/// Capped exponential backoff with jitter between half and all of the step.
fn backoff(failures: u32, config: &ClientConfig) -> Duration {
    if failures == 0 {
        return config.reconnect_min;
    }
    let step = config
        .reconnect_min
        .saturating_mul(1 << failures.min(16))
        .min(config.reconnect_max);
    let jitter = RandomState::new().hash_one((failures, Instant::now())) % 1000;
    step / 2 + step / 2 * u32::try_from(jitter).unwrap_or(0) / 1000
}

/// Returns when a `PING` on the current connection gets no reply in time.
async fn heartbeat(weak: &Weak<Inner>, config: &ClientConfig) {
    loop {
        tokio::time::sleep(config.heartbeat_interval).await;
        let Some(inner) = weak.upgrade() else { return };
        if inner
            .link
            .request(&Frame::Ping, config.request_timeout)
            .await
            .is_err()
        {
            return;
        }
    }
}

async fn establish(config: &ClientConfig) -> Result<(TcpStream, Vec<u8>, Welcome), ClientError> {
    let attempt = async {
        let mut stream = TcpStream::connect(&config.server)
            .await
            .map_err(|_| ClientError::Unavailable)?;
        stream
            .set_nodelay(true)
            .map_err(|_| ClientError::Unavailable)?;
        let mut hello = Vec::new();
        protocol::encode(
            0,
            &Frame::Hello {
                version: PROTOCOL_VERSION,
                wants_invalidations: true,
            },
            &mut hello,
        )
        .map_err(|e| ClientError::Invalid(e.to_string()))?;
        stream
            .write_all(&hello)
            .await
            .map_err(|_| ClientError::Unavailable)?;
        let mut buffer = Vec::with_capacity(READ_CHUNK);
        loop {
            match protocol::decode(&buffer, DEFAULT_MAX_FRAME) {
                Ok(Some(decoded)) => {
                    buffer.drain(..decoded.len);
                    return match decoded.frame {
                        Frame::Welcome(welcome) => Ok((stream, buffer, welcome)),
                        Frame::Error { code, message } => Err(ClientError::Server {
                            code: code.0,
                            message,
                        }),
                        other => Err(ClientError::Invalid(format!(
                            "expected WELCOME, got {other:?}"
                        ))),
                    };
                }
                Ok(None) => {}
                Err(e) => return Err(ClientError::Invalid(e.to_string())),
            }
            if stream
                .read_buf(&mut buffer)
                .await
                .map_err(|_| ClientError::Unavailable)?
                == 0
            {
                return Err(ClientError::Unavailable);
            }
        }
    };
    tokio::time::timeout(config.request_timeout, attempt)
        .await
        .map_err(|_| ClientError::Timeout)?
}

/// Reads replies and pushes, up to the frame limit the server announced.
async fn read_loop(
    mut reader: OwnedReadHalf,
    mut buffer: Vec<u8>,
    max_frame: u32,
    weak: &Weak<Inner>,
    conn: &Conn,
) {
    loop {
        let mut start = 0;
        loop {
            match protocol::decode(&buffer[start..], max_frame) {
                Ok(Some(decoded)) => {
                    start += decoded.len;
                    let Some(inner) = weak.upgrade() else { return };
                    match decoded.frame {
                        Frame::Invalidate { entries } => {
                            for (key, version) in &entries {
                                inner.coherence.invalidate(&inner.l1, key, *version);
                            }
                            inner
                                .metrics
                                .invalidations
                                .fetch_add(entries.len() as u64, Ordering::Relaxed);
                        }
                        Frame::Reset => {
                            inner.coherence.reset(&inner.l1);
                            inner.metrics.resets.fetch_add(1, Ordering::Relaxed);
                        }
                        frame => {
                            let waiter = conn
                                .pending
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .remove(&decoded.request_id);
                            if let Some(waiter) = waiter {
                                let _ = waiter.send(frame);
                            }
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => return,
            }
        }
        buffer.drain(..start);
        buffer.reserve(READ_CHUNK);
        match reader.read_buf(&mut buffer).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

async fn write_loop(mut writer: OwnedWriteHalf, mut outgoing: mpsc::UnboundedReceiver<Vec<u8>>) {
    let mut buffer = Vec::with_capacity(FLUSH_BYTES);
    while let Some(frame) = outgoing.recv().await {
        buffer.extend_from_slice(&frame);
        while buffer.len() < FLUSH_BYTES {
            match outgoing.try_recv() {
                Ok(frame) => buffer.extend_from_slice(&frame),
                Err(_) => break,
            }
        }
        if writer.write_all(&buffer).await.is_err() {
            return;
        }
        buffer.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_the_cap_with_jitter() {
        let config = ClientConfig::new("127.0.0.1:1");
        assert_eq!(backoff(0, &config), config.reconnect_min);
        for failures in 1..40 {
            let step = config
                .reconnect_min
                .saturating_mul(1 << failures.min(16))
                .min(config.reconnect_max);
            let wait = backoff(failures, &config);
            assert!(
                wait >= step / 2 && wait <= step,
                "failure {failures}: {wait:?} outside {step:?}"
            );
        }
        assert!(backoff(30, &config) <= config.reconnect_max);
    }
}
