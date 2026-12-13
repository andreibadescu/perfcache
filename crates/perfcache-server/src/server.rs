//! Listener, connections, invalidation fan-out and graceful shutdown.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use perfcache_core::protocol::{
    self, Decoded, ErrorCode, Frame, PROTOCOL_VERSION, Reply, SUPPORTED_VERSIONS, Status, Welcome,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use crate::config::Config;
use crate::http;
use crate::log::log;
use crate::metrics::Metrics;
use crate::store::Store;

/// Encoded replies queued per connection before the reader waits for the writer.
const REPLY_QUEUE: usize = 1024;
/// Bytes gathered before a write, so a busy connection batches replies.
const FLUSH_BYTES: usize = 64 * 1024;
/// Bytes requested from the socket per read.
const READ_CHUNK: usize = 16 * 1024;
/// While draining, a connection closes after receiving nothing for this long.
/// Requests the client already sent may still be held back by TCP flow control.
const DRAIN_QUIET: Duration = Duration::from_millis(250);
/// How often the background sweep visits one shard to drop expired entries.
const SWEEP_INTERVAL: Duration = Duration::from_millis(50);

/// Shared server state.
#[derive(Debug)]
pub struct State {
    /// The entries.
    pub store: Store,
    /// Counters for `/metrics`.
    pub metrics: Metrics,
    config: Config,
    run_id: u64,
    draining: AtomicBool,
    subscribers: RwLock<HashMap<u64, Arc<Subscriber>>>,
    next_connection: AtomicU64,
}

impl State {
    /// Returns whether shutdown has started.
    pub fn is_draining(&self) -> bool {
        self.draining.load(Ordering::Acquire)
    }

    /// Renders `/metrics`.
    pub fn render_metrics(&self) -> String {
        self.metrics.render(&self.store, self.is_draining())
    }

    /// Returns this run's random id.
    pub fn run_id(&self) -> u64 {
        self.run_id
    }

    /// Sends `(key, version)` to every subscriber except the writer's connection.
    fn broadcast(&self, origin: u64, key: &[u8], version: u64) {
        let subscribers = self
            .subscribers
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if subscribers.is_empty() || (subscribers.len() == 1 && subscribers.contains_key(&origin)) {
            return;
        }
        let key: Arc<[u8]> = Arc::from(key);
        for (id, subscriber) in subscribers.iter() {
            if *id != origin {
                subscriber.push(&key, version, &self.metrics);
            }
        }
    }
}

#[derive(Debug)]
enum Push {
    Invalidate(Arc<[u8]>, u64),
    Reset,
}

/// A connection that asked for invalidations, with a bounded queue.
#[derive(Debug)]
struct Subscriber {
    queue: mpsc::UnboundedSender<Push>,
    queued: AtomicUsize,
    overflowed: AtomicBool,
    limit: usize,
}

impl Subscriber {
    /// Queues an invalidation. Past the limit, queues one reset instead and drops
    /// invalidations until the writer has sent it.
    fn push(&self, key: &Arc<[u8]>, version: u64, metrics: &Metrics) {
        if self.overflowed.load(Ordering::Acquire) {
            return;
        }
        if self.queued.load(Ordering::Acquire) >= self.limit {
            if !self.overflowed.swap(true, Ordering::AcqRel) {
                let _ = self.queue.send(Push::Reset);
                Metrics::inc(&metrics.resets_sent);
            }
            return;
        }
        self.queued.fetch_add(1, Ordering::AcqRel);
        let _ = self.queue.send(Push::Invalidate(key.clone(), version));
    }
}

/// A running server.
#[derive(Debug)]
pub struct Server {
    addr: SocketAddr,
    http_addr: SocketAddr,
    state: Arc<State>,
    shutdown: watch::Sender<bool>,
    done: tokio::task::JoinHandle<bool>,
}

impl Server {
    /// Binds both listeners and starts serving.
    ///
    /// # Errors
    ///
    /// Fails if either address cannot be bound.
    pub async fn start(config: Config) -> io::Result<Self> {
        let listener = TcpListener::bind(config.listen).await?;
        let http_listener = TcpListener::bind(config.http_listen).await?;
        let (addr, http_addr) = (listener.local_addr()?, http_listener.local_addr()?);
        let state = Arc::new(State {
            store: Store::new(config.memory_limit, config.shards),
            metrics: Metrics::default(),
            run_id: RandomState::new().hash_one((std::process::id(), Instant::now())),
            draining: AtomicBool::new(false),
            subscribers: RwLock::new(HashMap::new()),
            next_connection: AtomicU64::new(1),
            config,
        });
        let (shutdown, signal) = watch::channel(false);
        let http = tokio::spawn(http::serve(http_listener, state.clone()));
        let sweeper = tokio::spawn(sweep(state.clone()));
        let done = tokio::spawn({
            let state = state.clone();
            async move {
                let drained = serve(listener, state, signal).await;
                sweeper.abort();
                http.abort();
                drained
            }
        });
        log(
            "info",
            &format!("listening on {addr}, health and metrics on {http_addr}"),
        );
        Ok(Self {
            addr,
            http_addr,
            state,
            shutdown,
            done,
        })
    }

    /// Returns the client address.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Returns the health and metrics address.
    #[must_use]
    pub fn http_addr(&self) -> SocketAddr {
        self.http_addr
    }

    /// Returns the shared state.
    #[must_use]
    pub fn state(&self) -> &Arc<State> {
        &self.state
    }

    /// Stops accepting connections and drains the open ones.
    pub fn shutdown(&self) {
        self.state.draining.store(true, Ordering::Release);
        self.shutdown.send_replace(true);
    }

    /// Waits until every connection has closed or the drain timeout passed.
    /// Returns `true` if every connection finished in time.
    pub async fn wait(self) -> bool {
        self.done.await.unwrap_or(false)
    }
}

async fn serve(
    listener: TcpListener,
    state: Arc<State>,
    mut shutdown: watch::Receiver<bool>,
) -> bool {
    let mut connections = JoinSet::new();
    let for_connections = shutdown.clone();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    let (state, shutdown) = (state.clone(), for_connections.clone());
                    connections.spawn(connection(stream, peer, state, shutdown));
                }
                Err(e) => log("warn", &format!("accept failed: {e}")),
            },
            Some(_) = connections.join_next() => {}
            _ = shutdown.wait_for(|stop| *stop) => break,
        }
    }
    drop(listener);
    let timeout = state.config.drain_timeout;
    log(
        "info",
        &format!(
            "draining {} connections, timeout {timeout:?}",
            connections.len()
        ),
    );
    let drained = tokio::time::timeout(timeout, async {
        while connections.join_next().await.is_some() {}
    })
    .await
    .is_ok();
    if !drained {
        log(
            "warn",
            &format!(
                "drain timeout passed, closing {} connections",
                connections.len()
            ),
        );
        connections.shutdown().await;
    }
    drained
}

async fn sweep(state: Arc<State>) {
    let mut interval = tokio::time::interval(SWEEP_INTERVAL);
    for shard in (0..state.store.shard_count()).cycle() {
        interval.tick().await;
        state.store.sweep(shard);
    }
}

/// Removes the connection's subscription and adjusts the gauge when it ends.
struct Registration<'a> {
    state: &'a State,
    id: u64,
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.state
            .subscribers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
        self.state
            .metrics
            .connections
            .fetch_sub(1, Ordering::Relaxed);
    }
}

async fn connection(
    stream: TcpStream,
    peer: SocketAddr,
    state: Arc<State>,
    shutdown: watch::Receiver<bool>,
) {
    let id = state.next_connection.fetch_add(1, Ordering::Relaxed);
    state.metrics.connections.fetch_add(1, Ordering::Relaxed);
    Metrics::inc(&state.metrics.connections_total);
    let _registration = Registration { state: &state, id };
    let _ = stream.set_nodelay(true);
    let (reader, writer) = stream.into_split();
    let (replies, reply_queue) = mpsc::channel(REPLY_QUEUE);
    let (push_sender, push_queue) = mpsc::unbounded_channel();
    let subscriber = Arc::new(Subscriber {
        queue: push_sender,
        queued: AtomicUsize::new(0),
        overflowed: AtomicBool::new(false),
        limit: state.config.invalidation_queue,
    });
    let mut connection = Connection {
        id,
        peer,
        state: &state,
        replies,
        subscriber: subscriber.clone(),
        handshaken: false,
    };
    let write = write_loop(writer, reply_queue, push_queue, subscriber, &state);
    let read = async move {
        connection.read_loop(reader, shutdown).await;
        // Dropping the connection closes the reply queue, which lets the writer finish.
    };
    let ((), written) = tokio::join!(read, write);
    if let Err(e) = written {
        log("debug", &format!("connection {peer}: write failed: {e}"));
    }
}

struct Connection<'a> {
    id: u64,
    peer: SocketAddr,
    state: &'a State,
    replies: mpsc::Sender<Vec<u8>>,
    subscriber: Arc<Subscriber>,
    handshaken: bool,
}

enum Next {
    Continue,
    Close,
}

impl Connection<'_> {
    async fn read_loop(&mut self, mut reader: OwnedReadHalf, mut shutdown: watch::Receiver<bool>) {
        let max_frame = self.state.config.max_frame;
        let mut buffer = Vec::with_capacity(READ_CHUNK);
        let mut draining = *shutdown.borrow();
        loop {
            let mut start = 0;
            loop {
                match protocol::decode(&buffer[start..], max_frame) {
                    Ok(Some(decoded)) => {
                        start += decoded.len;
                        if matches!(self.handle(decoded).await, Next::Close) {
                            return;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        log(
                            "warn",
                            &format!("connection {}: closing after bad frame: {e}", self.peer),
                        );
                        Metrics::inc(&self.state.metrics.frame_errors);
                        self.error(0, ErrorCode::BAD_REQUEST, e.to_string()).await;
                        return;
                    }
                }
            }
            buffer.drain(..start);
            buffer.reserve(READ_CHUNK);
            if draining {
                // Answer requests still on their way until the client goes quiet or
                // closes. The drain timeout bounds a client that keeps sending.
                match tokio::time::timeout(DRAIN_QUIET, reader.read_buf(&mut buffer)).await {
                    Ok(Ok(n)) if n > 0 => continue,
                    _ => return,
                }
            }
            tokio::select! {
                read = reader.read_buf(&mut buffer) => match read {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                },
                _ = shutdown.wait_for(|stop| *stop) => draining = true,
            }
        }
    }

    async fn handle(
        &mut self,
        Decoded {
            request_id, frame, ..
        }: Decoded,
    ) -> Next {
        let state = self.state;
        if !self.handshaken {
            return self.handshake(request_id, frame).await;
        }
        let reply = match frame {
            Frame::Get { key } => {
                Metrics::inc(&state.metrics.gets);
                match state.store.get(&key) {
                    Some(found) => {
                        Metrics::inc(&state.metrics.hits);
                        Reply {
                            status: Status::Ok,
                            version: found.version,
                            ttl_ms: found.ttl_ms,
                            value: found.value.to_vec(),
                        }
                    }
                    None => not_found(),
                }
            }
            Frame::Set { key, value, ttl_ms } => {
                Metrics::inc(&state.metrics.sets);
                let max = state.config.max_value_size;
                if value.len() > max as usize {
                    Metrics::inc(&state.metrics.values_too_large);
                    let message = format!(
                        "value of {} bytes exceeds the maximum of {max}",
                        value.len()
                    );
                    return self
                        .error(request_id, ErrorCode::VALUE_TOO_LARGE, message)
                        .await;
                }
                let written = state.store.set(&key, &value, ttl_ms);
                state.broadcast(self.id, &key, written.version);
                Reply {
                    status: Status::Ok,
                    version: written.version,
                    ttl_ms,
                    value: Vec::new(),
                }
            }
            Frame::Del { key } => {
                Metrics::inc(&state.metrics.dels);
                match state.store.delete(&key) {
                    Some(version) => {
                        state.broadcast(self.id, &key, version);
                        Reply {
                            status: Status::Ok,
                            version,
                            ttl_ms: 0,
                            value: Vec::new(),
                        }
                    }
                    None => not_found(),
                }
            }
            Frame::Ping => {
                Metrics::inc(&state.metrics.pings);
                Reply {
                    status: Status::Ok,
                    version: 0,
                    ttl_ms: 0,
                    value: Vec::new(),
                }
            }
            other => {
                log(
                    "warn",
                    &format!(
                        "connection {}: closing after unexpected {}",
                        self.peer,
                        name(&other)
                    ),
                );
                Metrics::inc(&state.metrics.frame_errors);
                self.error(
                    request_id,
                    ErrorCode::BAD_REQUEST,
                    format!("unexpected {}", name(&other)),
                )
                .await;
                return Next::Close;
            }
        };
        self.send(request_id, &Frame::Reply(reply)).await
    }

    async fn handshake(&mut self, request_id: u32, frame: Frame) -> Next {
        let state = self.state;
        let Frame::Hello {
            version,
            wants_invalidations,
        } = frame
        else {
            log(
                "warn",
                &format!(
                    "connection {}: first frame was {}, not HELLO",
                    self.peer,
                    name(&frame)
                ),
            );
            Metrics::inc(&state.metrics.frame_errors);
            self.error(
                request_id,
                ErrorCode::HANDSHAKE_REQUIRED,
                "send HELLO first".into(),
            )
            .await;
            return Next::Close;
        };
        let supported = SUPPORTED_VERSIONS
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        if !SUPPORTED_VERSIONS.contains(&version) {
            log(
                "info",
                &format!(
                    "connection {}: refused protocol version {version}",
                    self.peer
                ),
            );
            Metrics::inc(&state.metrics.version_refusals);
            let message =
                format!("unsupported protocol version {version}; supported versions: {supported}");
            self.error(request_id, ErrorCode::UNSUPPORTED_VERSION, message)
                .await;
            return Next::Close;
        }
        if wants_invalidations {
            state
                .subscribers
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(self.id, self.subscriber.clone());
        }
        self.handshaken = true;
        let welcome = Welcome {
            versions: SUPPORTED_VERSIONS.to_vec(),
            max_frame: state.config.max_frame,
            max_value: state.config.max_value_size,
            run_id: state.run_id,
        };
        debug_assert_eq!(welcome.versions.first(), Some(&PROTOCOL_VERSION));
        self.send(request_id, &Frame::Welcome(welcome)).await
    }

    /// Sends an error. A value-too-large error keeps the connection open.
    async fn error(&self, request_id: u32, code: ErrorCode, message: String) -> Next {
        self.send(request_id, &Frame::Error { code, message }).await
    }

    async fn send(&self, request_id: u32, frame: &Frame) -> Next {
        let mut bytes = Vec::new();
        if protocol::encode(request_id, frame, &mut bytes).is_err()
            || self.replies.send(bytes).await.is_err()
        {
            return Next::Close;
        }
        Next::Continue
    }
}

fn not_found() -> Reply {
    Reply {
        status: Status::NotFound,
        version: 0,
        ttl_ms: 0,
        value: Vec::new(),
    }
}

fn name(frame: &Frame) -> &'static str {
    match frame {
        Frame::Hello { .. } => "HELLO",
        Frame::Get { .. } => "GET",
        Frame::Set { .. } => "SET",
        Frame::Del { .. } => "DEL",
        Frame::Ping => "PING",
        Frame::Welcome(_) => "WELCOME",
        Frame::Reply(_) => "REPLY",
        Frame::Error { .. } => "ERROR",
        Frame::Invalidate { .. } => "INVALIDATE",
        Frame::Reset => "RESET",
    }
}

/// Writes replies and pushed invalidations, batching whatever is queued into one
/// write. Returns when the reader has finished and every reply is written.
async fn write_loop(
    mut writer: OwnedWriteHalf,
    mut replies: mpsc::Receiver<Vec<u8>>,
    mut pushes: mpsc::UnboundedReceiver<Push>,
    subscriber: Arc<Subscriber>,
    state: &State,
) -> io::Result<()> {
    let max_frame = state.config.max_frame as usize;
    let mut buffer = Vec::with_capacity(FLUSH_BYTES);
    let mut invalidations: Vec<(Vec<u8>, u64)> = Vec::new();
    let mut reset_pending = false;
    let mut open = true;
    while open {
        tokio::select! {
            biased;
            reply = replies.recv() => match reply {
                Some(bytes) => buffer.extend_from_slice(&bytes),
                None => open = false,
            },
            Some(push) = pushes.recv() => reset_pending |= take_push(push, &subscriber, &mut invalidations, &mut buffer),
        }
        while buffer.len() < FLUSH_BYTES {
            match replies.try_recv() {
                Ok(bytes) => buffer.extend_from_slice(&bytes),
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    open = false;
                    break;
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
            }
        }
        while let Ok(push) = pushes.try_recv() {
            reset_pending |= take_push(push, &subscriber, &mut invalidations, &mut buffer);
        }
        let sent = invalidations.len() as u64;
        encode_invalidations(&mut invalidations, &mut buffer, max_frame);
        state
            .metrics
            .invalidations_sent
            .fetch_add(sent, Ordering::Relaxed);
        if !buffer.is_empty() {
            writer.write_all(&buffer).await?;
            buffer.clear();
        }
        if reset_pending {
            // Invalidations stay dropped until the reset has been written, so a
            // client that is still stalled gets one reset, not one per overflow.
            subscriber.overflowed.store(false, Ordering::Release);
            reset_pending = false;
        }
    }
    writer.shutdown().await
}

/// Takes one queued push. Returns `true` for a reset.
fn take_push(
    push: Push,
    subscriber: &Subscriber,
    invalidations: &mut Vec<(Vec<u8>, u64)>,
    buffer: &mut Vec<u8>,
) -> bool {
    match push {
        Push::Invalidate(key, version) => {
            subscriber.queued.fetch_sub(1, Ordering::AcqRel);
            // After an overflow, everything queued before the reset is covered by it.
            if !subscriber.overflowed.load(Ordering::Acquire) {
                invalidations.push((key.to_vec(), version));
            }
            false
        }
        Push::Reset => {
            invalidations.clear();
            let _ = protocol::encode(0, &Frame::Reset, buffer);
            true
        }
    }
}

/// Encodes pending invalidations into as few frames as fit the frame limit.
fn encode_invalidations(
    invalidations: &mut Vec<(Vec<u8>, u64)>,
    buffer: &mut Vec<u8>,
    max_frame: usize,
) {
    let mut batch = Vec::new();
    let mut size = 0;
    for (key, version) in invalidations.drain(..) {
        let entry = key.len() + 10;
        if !batch.is_empty() && size + entry + 16 > max_frame {
            let _ = protocol::encode(
                0,
                &Frame::Invalidate {
                    entries: std::mem::take(&mut batch),
                },
                buffer,
            );
            size = 0;
        }
        size += entry;
        batch.push((key, version));
    }
    if !batch.is_empty() {
        let _ = protocol::encode(0, &Frame::Invalidate { entries: batch }, buffer);
    }
}
