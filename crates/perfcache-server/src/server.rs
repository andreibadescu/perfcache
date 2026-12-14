//! Listener, connections, invalidation fan-out and graceful shutdown.

use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use perfcache_core::protocol::{
    self, Decoded, ErrorCode, Frame, Opcode, PROTOCOL_VERSION, Reply, SUPPORTED_VERSIONS, Status,
    Welcome,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, watch};
use tokio::task::JoinSet;

use crate::config::Config;
use crate::http;
use crate::log::{Throttle, log, suppressed};
use crate::metrics::Metrics;
use crate::store::{Found, Store};

/// Encoded replies queued per connection before the reader waits for the writer.
const REPLY_QUEUE: usize = 1024;
/// Bytes of invalidations, keys and per-entry overhead, queued for one subscriber
/// before it gets a reset.
const INVALIDATION_BYTES: usize = 1 << 20;
/// What a queued invalidation costs beyond its key: the shared key's header, the
/// queue node and the entry in the writer's batch.
const INVALIDATION_OVERHEAD: usize = 64;
/// Read buffers above this size are returned to the allocator once no large frame
/// is arriving.
const READ_BUFFER_KEEP: usize = 1 << 20;
/// First wait after a failed accept. It doubles up to the maximum.
const ACCEPT_BACKOFF_MIN: Duration = Duration::from_millis(10);
/// Longest wait after a failed accept.
const ACCEPT_BACKOFF_MAX: Duration = Duration::from_secs(1);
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

/// Reply bytes a connection holds before its reader waits for the writer: at
/// least 1 MiB, and enough for the largest value.
#[must_use]
pub fn reply_budget(config: &Config) -> usize {
    (config.max_value_size as usize + 64 * 1024).max(1 << 20)
}

/// A connection that asked for invalidations, with a queue bounded in entries
/// and in key bytes.
#[derive(Debug)]
struct Subscriber {
    queue: mpsc::UnboundedSender<Push>,
    queued: AtomicUsize,
    queued_bytes: AtomicUsize,
    overflowed: AtomicBool,
    limit: usize,
}

impl Subscriber {
    /// Queues an invalidation. Past either limit, queues one reset instead and
    /// drops invalidations until the writer has sent it.
    fn push(&self, key: &Arc<[u8]>, version: u64, metrics: &Metrics) {
        if self.overflowed.load(Ordering::Acquire) {
            return;
        }
        let cost = key.len() + INVALIDATION_OVERHEAD;
        if self.queued.load(Ordering::Acquire) >= self.limit
            || self.queued_bytes.load(Ordering::Acquire) + cost > INVALIDATION_BYTES
        {
            if !self.overflowed.swap(true, Ordering::AcqRel) {
                let _ = self.queue.send(Push::Reset);
                Metrics::inc(&metrics.resets_sent);
            }
            return;
        }
        self.queued.fetch_add(1, Ordering::AcqRel);
        self.queued_bytes.fetch_add(cost, Ordering::AcqRel);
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
    let limit = state.config.max_connections;
    let (mut accept_errors, mut refusals) = (Throttle::default(), Throttle::default());
    let mut backoff = ACCEPT_BACKOFF_MIN;
    loop {
        let mut pause = None;
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, peer)) => {
                    backoff = ACCEPT_BACKOFF_MIN;
                    let open = usize::try_from(state.metrics.connections.load(Ordering::Relaxed)).unwrap_or(0);
                    if open >= limit {
                        Metrics::inc(&state.metrics.connections_refused);
                        if let Some(held) = refusals.allow() {
                            log("warn", &format!("refused {peer}: {limit} connections open{}", suppressed(held)));
                        }
                        tokio::spawn(refuse(stream, limit));
                        continue;
                    }
                    state.metrics.connections.fetch_add(1, Ordering::Relaxed);
                    let (state, shutdown) = (state.clone(), for_connections.clone());
                    connections.spawn(connection(stream, peer, state, shutdown));
                }
                Err(e) => {
                    // Out of file descriptors, accept fails at once until a connection
                    // closes, so wait rather than spin, and log once a second at most.
                    if let Some(held) = accept_errors.allow() {
                        log("warn", &format!("accept failed: {e}{}", suppressed(held)));
                    }
                    pause = Some(backoff);
                    backoff = (backoff * 2).min(ACCEPT_BACKOFF_MAX);
                }
            },
            Some(_) = connections.join_next() => {}
            _ = shutdown.wait_for(|stop| *stop) => break,
        }
        if let Some(pause) = pause {
            tokio::select! {
                () = tokio::time::sleep(pause) => {}
                _ = shutdown.wait_for(|stop| *stop) => break,
            }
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

/// Tells a connection over the limit why it is closed, without waiting long.
async fn refuse(mut stream: TcpStream, limit: usize) {
    let refusal = Frame::Error {
        code: ErrorCode::TOO_MANY_CONNECTIONS,
        message: format!("the server serves at most {limit} connections"),
    };
    let mut bytes = Vec::new();
    if protocol::encode(0, &refusal, &mut bytes).is_ok() {
        let _ = tokio::time::timeout(Duration::from_secs(1), async {
            stream.write_all(&bytes).await?;
            stream.shutdown().await
        })
        .await;
    }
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
    // The accept loop counted this connection in the gauge; the registration
    // takes it off again.
    let id = state.next_connection.fetch_add(1, Ordering::Relaxed);
    Metrics::inc(&state.metrics.connections_total);
    let _registration = Registration { state: &state, id };
    let _ = stream.set_nodelay(true);
    let (reader, writer) = stream.into_split();
    let (replies, reply_queue) = mpsc::channel(REPLY_QUEUE);
    let (push_sender, push_queue) = mpsc::unbounded_channel();
    let subscriber = Arc::new(Subscriber {
        queue: push_sender,
        queued: AtomicUsize::new(0),
        queued_bytes: AtomicUsize::new(0),
        overflowed: AtomicBool::new(false),
        limit: state.config.invalidation_queue,
    });
    let budget = reply_budget(&state.config);
    let mut connection = Connection {
        id,
        peer,
        state: &state,
        replies,
        budget: Arc::new(Semaphore::new(budget)),
        budget_bytes: budget,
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

/// An encoded reply with the share of the connection's reply budget it holds
/// until written.
type Queued = (Vec<u8>, OwnedSemaphorePermit);

struct Connection<'a> {
    id: u64,
    peer: SocketAddr,
    state: &'a State,
    replies: mpsc::Sender<Queued>,
    budget: Arc<Semaphore>,
    budget_bytes: usize,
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
        let max_value = self.state.config.max_value_size as usize;
        let handshake_timeout = self.state.config.handshake_timeout;
        let handshake_deadline = tokio::time::Instant::now() + handshake_timeout;
        let mut buffer = Vec::with_capacity(READ_CHUNK);
        let mut draining = *shutdown.borrow();
        loop {
            let mut start = 0;
            loop {
                // A frame the connection must not send is refused from its header,
                // without waiting for the rest or decoding it.
                if let Some(header) = protocol::peek_header(&buffer[start..]) {
                    match header.opcode {
                        Some(Opcode::Hello) => {}
                        op if !self.handshaken => {
                            let what = op.map_or("an unknown frame", Opcode::name);
                            self.refuse_before_hello(header.request_id, what).await;
                            return;
                        }
                        Some(op) if !op.from_client() => {
                            self.refuse_unexpected(header.request_id, op.name()).await;
                            return;
                        }
                        // Unknown opcodes after the handshake are refused by decode,
                        // which names them, before it copies anything.
                        _ => {}
                    }
                }
                // An oversized value is refused from the buffer, without decoding it,
                // so it is never copied out only to be dropped.
                if let Some(set) = protocol::peek_set(&buffer[start..])
                    && self.handshaken
                    && set.flags == 0
                    && set.value_len > max_value
                    && set.fits(max_frame)
                {
                    if buffer.len() - start < set.len {
                        break;
                    }
                    start += set.len;
                    if matches!(
                        self.refuse_value(set.request_id, set.value_len).await,
                        Next::Close
                    ) {
                        return;
                    }
                    continue;
                }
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
            reserve_read(&mut buffer);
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
                () = tokio::time::sleep_until(handshake_deadline), if !self.handshaken => {
                    log(
                        "info",
                        &format!("connection {}: no HELLO within {handshake_timeout:?}, closing", self.peer),
                    );
                    return;
                }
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
                let found = state.store.get(&key);
                // The key must not stay alive while the reply waits for budget.
                drop(key);
                if found.is_some() {
                    Metrics::inc(&state.metrics.hits);
                }
                return self.send_found(request_id, found).await;
            }
            Frame::Set { key, value, ttl_ms } => {
                if value.len() > state.config.max_value_size as usize {
                    let len = value.len();
                    // The refused value must not stay alive while the error waits.
                    drop((key, value));
                    return self.refuse_value(request_id, len).await;
                }
                Metrics::inc(&state.metrics.sets);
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
                // Other clients may hold copies L2 has evicted, so every delete is sent.
                let deleted = state.store.delete(&key);
                state.broadcast(self.id, &key, deleted.version);
                if deleted.existed {
                    Reply {
                        status: Status::Ok,
                        version: deleted.version,
                        ttl_ms: 0,
                        value: Vec::new(),
                    }
                } else {
                    not_found()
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
                let what = name(&other);
                drop(other);
                self.refuse_unexpected(request_id, what).await;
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
            let what = name(&frame);
            drop(frame);
            self.refuse_before_hello(request_id, what).await;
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

    /// Refuses a first frame that is not `HELLO`. The caller closes the connection.
    async fn refuse_before_hello(&self, request_id: u32, what: &str) {
        log(
            "warn",
            &format!(
                "connection {}: first frame was {what}, not HELLO",
                self.peer
            ),
        );
        Metrics::inc(&self.state.metrics.frame_errors);
        let message = "send HELLO first".to_owned();
        self.error(request_id, ErrorCode::HANDSHAKE_REQUIRED, message)
            .await;
    }

    /// Refuses a frame clients must not send. The caller closes the connection.
    async fn refuse_unexpected(&self, request_id: u32, what: &str) {
        log(
            "warn",
            &format!("connection {}: closing after unexpected {what}", self.peer),
        );
        Metrics::inc(&self.state.metrics.frame_errors);
        let message = format!("unexpected {what}");
        self.error(request_id, ErrorCode::BAD_REQUEST, message)
            .await;
    }

    /// Refuses a write whose value is over the limit. The connection stays open.
    async fn refuse_value(&self, request_id: u32, len: usize) -> Next {
        let metrics = &self.state.metrics;
        Metrics::inc(&metrics.sets);
        Metrics::inc(&metrics.values_too_large);
        let max = self.state.config.max_value_size;
        let message = format!("value of {len} bytes exceeds the maximum of {max}");
        self.error(request_id, ErrorCode::VALUE_TOO_LARGE, message)
            .await
    }

    /// Sends an error. A value-too-large error keeps the connection open.
    async fn error(&self, request_id: u32, code: ErrorCode, message: String) -> Next {
        self.send(request_id, &Frame::Error { code, message }).await
    }

    /// Queues a small reply once the reply budget has room for it. A client that
    /// stops reading stops this connection's reader here, so its requests wait in
    /// the kernel's socket buffers rather than as replies in memory.
    async fn send(&self, request_id: u32, frame: &Frame) -> Next {
        let mut bytes = Vec::new();
        if protocol::encode(request_id, frame, &mut bytes).is_err() {
            return Next::Close;
        }
        let Some(permit) = self.reserve(bytes.len()).await else {
            return Next::Close;
        };
        self.queue(bytes, permit).await
    }

    /// Queues a `GET` reply. Its share of the budget is taken before the reply is
    /// built, and the stored value is copied once, into the reply.
    async fn send_found(&self, request_id: u32, found: Option<Found>) -> Next {
        let len = protocol::reply_len(found.as_ref().map_or(0, |f| f.value.len()));
        let Some(permit) = self.reserve(len).await else {
            return Next::Close;
        };
        let mut bytes = Vec::with_capacity(len);
        let encoded = match found {
            Some(f) => protocol::encode_reply(
                request_id,
                Status::Ok,
                f.version,
                f.ttl_ms,
                &f.value,
                &mut bytes,
            ),
            None => protocol::encode_reply(request_id, Status::NotFound, 0, 0, &[], &mut bytes),
        };
        if encoded.is_err() {
            return Next::Close;
        }
        self.queue(bytes, permit).await
    }

    /// Waits for a reply's share of the budget. A reply larger than the budget
    /// takes all of it.
    async fn reserve(&self, len: usize) -> Option<OwnedSemaphorePermit> {
        let share = u32::try_from(len.min(self.budget_bytes)).unwrap_or(u32::MAX);
        self.budget.clone().acquire_many_owned(share).await.ok()
    }

    async fn queue(&self, bytes: Vec<u8>, permit: OwnedSemaphorePermit) -> Next {
        if self.replies.send((bytes, permit)).await.is_err() {
            return Next::Close;
        }
        Next::Continue
    }
}

/// Makes room for the rest of a large frame that has started, reserved once and
/// exactly with a chunk to spare, so amortized growth cannot double the buffer
/// past the frame limit. Otherwise makes room for one more chunk; the partial
/// frame left is small, so the buffer stays a few chunks long. A large buffer is
/// given back once no large frame arrives.
fn reserve_read(buffer: &mut Vec<u8>) {
    match protocol::declared_len(buffer) {
        Some(total) if total > buffer.len() + READ_CHUNK => {
            buffer.reserve_exact(total - buffer.len() + READ_CHUNK);
        }
        _ => {
            if buffer.capacity() > READ_BUFFER_KEEP {
                buffer.shrink_to(buffer.len() + READ_CHUNK);
            }
            buffer.reserve(READ_CHUNK);
        }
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
    mut replies: mpsc::Receiver<Queued>,
    mut pushes: mpsc::UnboundedReceiver<Push>,
    subscriber: Arc<Subscriber>,
    state: &State,
) -> io::Result<()> {
    let max_frame = state.config.max_frame as usize;
    let mut buffer = Vec::with_capacity(FLUSH_BYTES);
    // Replies taken from the queue, with their budget shares, until written.
    let mut pending: Vec<Queued> = Vec::new();
    let mut pending_bytes = 0;
    let mut invalidations: Vec<(Vec<u8>, u64)> = Vec::new();
    let mut reset_pending = false;
    let mut open = true;
    while open {
        tokio::select! {
            biased;
            reply = replies.recv() => match reply {
                Some(queued) => {
                    pending_bytes += queued.0.len();
                    pending.push(queued);
                }
                None => open = false,
            },
            Some(push) = pushes.recv() => reset_pending |= take_push(push, &subscriber, &mut invalidations),
        }
        while pending_bytes < FLUSH_BYTES {
            match replies.try_recv() {
                Ok(queued) => {
                    pending_bytes += queued.0.len();
                    pending.push(queued);
                }
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    open = false;
                    break;
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
            }
        }
        // At most the queue's byte cap per batch, so the batch being written stays
        // within it however fast other connections write.
        let mut taken = 0;
        while taken < INVALIDATION_BYTES
            && let Ok(push) = pushes.try_recv()
        {
            if let Push::Invalidate(key, _) = &push {
                taken += key.len() + INVALIDATION_OVERHEAD;
            }
            reset_pending |= take_push(push, &subscriber, &mut invalidations);
        }
        pending_bytes = 0;
        write_replies(&mut writer, &mut pending, &mut buffer).await?;
        // A reset follows the replies batched with it, so a reply the client reads
        // before the reset is discarded by the client, and a key it reads after the
        // reset is invalidated again.
        if reset_pending {
            // Invalidations resume before the reset is written: those queued from
            // here follow it, so none can be lost between the client reading the
            // reset and reading a key again. A client still stalled may get one
            // more reset.
            subscriber.overflowed.store(false, Ordering::Release);
            reset_pending = false;
            let _ = protocol::encode(0, &Frame::Reset, &mut buffer);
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
            // A large batch of invalidations does not keep its buffer.
            if buffer.capacity() > 2 * FLUSH_BYTES {
                buffer = Vec::with_capacity(FLUSH_BYTES);
            }
        }
    }
    writer.shutdown().await
}

/// Writes replies in order: small ones gathered in `buffer`, large ones from their
/// own allocation, so a large reply is never held twice. Each reply's budget share
/// is returned once it has been written. Leaves `buffer` empty.
async fn write_replies(
    writer: &mut OwnedWriteHalf,
    pending: &mut Vec<Queued>,
    buffer: &mut Vec<u8>,
) -> io::Result<()> {
    let mut held = Vec::new();
    for (bytes, permit) in pending.drain(..) {
        if bytes.len() < FLUSH_BYTES {
            buffer.extend_from_slice(&bytes);
            held.push(permit);
            continue;
        }
        if !buffer.is_empty() {
            writer.write_all(buffer).await?;
            buffer.clear();
            held.clear();
        }
        writer.write_all(&bytes).await?;
    }
    if !buffer.is_empty() {
        writer.write_all(buffer).await?;
        buffer.clear();
    }
    Ok(())
}

/// Takes one queued push. Returns `true` for a reset.
fn take_push(push: Push, subscriber: &Subscriber, invalidations: &mut Vec<(Vec<u8>, u64)>) -> bool {
    match push {
        Push::Invalidate(key, version) => {
            subscriber.queued.fetch_sub(1, Ordering::AcqRel);
            subscriber
                .queued_bytes
                .fetch_sub(key.len() + INVALIDATION_OVERHEAD, Ordering::AcqRel);
            // After an overflow, everything queued before the reset is covered by it.
            if !subscriber.overflowed.load(Ordering::Acquire) {
                invalidations.push((key.to_vec(), version));
            }
            false
        }
        Push::Reset => {
            invalidations.clear();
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
