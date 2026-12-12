//! The two-tier client: an L1 cache kept coherent with a shared L2 server.

mod coherence;
mod connection;

use std::error::Error;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use perfcache_core::protocol::{Frame, Reply, Status};
use tokio::sync::watch;

use crate::cache::{Cache, Loaded};
use crate::error::LoadError;
use coherence::{Coherence, L1, Versioned};
use connection::Link;

/// Client settings.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    /// The L2 server as `host:port`, resolved on every connection attempt.
    pub server: String,
    /// L1 capacity in bytes.
    pub l1_capacity: u64,
    /// L1 time to live, and the L2 TTL for values written by `get_or_load`.
    /// `None` keeps entries until evicted or invalidated.
    pub time_to_live: Option<Duration>,
    /// When `get_or_load` refreshes L1 entries in the background. `None` never does.
    pub refresh_after: Option<Duration>,
    /// Limit for connecting and for each request.
    pub request_timeout: Duration,
    /// First reconnect delay.
    pub reconnect_min: Duration,
    /// Longest reconnect delay.
    pub reconnect_max: Duration,
}

impl ClientConfig {
    /// Settings for a server address with defaults: 64 MiB of L1, a 5-minute TTL,
    /// no refresh, 1 s request timeout, reconnect delays from 50 ms to 2 s.
    #[must_use]
    pub fn new(server: impl Into<String>) -> Self {
        Self {
            server: server.into(),
            l1_capacity: 64 << 20,
            time_to_live: Some(Duration::from_secs(300)),
            refresh_after: None,
            request_timeout: Duration::from_secs(1),
            reconnect_min: Duration::from_millis(50),
            reconnect_max: Duration::from_secs(2),
        }
    }
}

/// Why a request to L2 failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// There is no connection to L2 right now.
    Unavailable,
    /// L2 did not answer within the request timeout.
    Timeout,
    /// L2 refused the request.
    Server {
        /// The protocol error code.
        code: u16,
        /// The server's explanation.
        message: String,
    },
    /// The request or reply was not valid, for example a key over 64 KiB.
    Invalid(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("L2 server unavailable"),
            Self::Timeout => f.write_str("L2 server did not answer in time"),
            Self::Server { code, message } => write!(f, "L2 server error {code}: {message}"),
            Self::Invalid(reason) => write!(f, "invalid request or reply: {reason}"),
        }
    }
}

impl Error for ClientError {}

/// A snapshot of the client's counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClientMetrics {
    /// Reads answered by L1.
    pub l1_hits: u64,
    /// Reads that L1 could not answer.
    pub l1_misses: u64,
    /// L2 reads that found a value.
    pub l2_hits: u64,
    /// L2 reads that found nothing.
    pub l2_misses: u64,
    /// L2 requests that failed, for example during an outage.
    pub l2_errors: u64,
    /// Calls to application loaders.
    pub loader_calls: u64,
    /// Invalidations received.
    pub invalidations: u64,
    /// Resets received from a server that dropped invalidations for this client.
    pub resets: u64,
    /// Reconnections after a lost connection. Each one clears L1.
    pub reconnects: u64,
    /// Whether a connection is open now.
    pub connected: bool,
}

#[derive(Debug, Default)]
struct Counters {
    lookups: AtomicU64,
    l1_misses: AtomicU64,
    l2_hits: AtomicU64,
    l2_misses: AtomicU64,
    l2_errors: AtomicU64,
    loader_calls: AtomicU64,
    invalidations: AtomicU64,
    resets: AtomicU64,
    reconnects: AtomicU64,
}

impl Counters {
    fn inc(&self, counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Debug)]
struct Inner {
    l1: L1,
    coherence: Coherence,
    link: Link,
    metrics: Counters,
    config: ClientConfig,
    connected: watch::Sender<bool>,
    stop: watch::Sender<bool>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}

/// A two-tier cache client. Cloning is cheap and clones share L1 and the connection.
///
/// Reads try L1, then L2. Writes go to L2, which pushes invalidations to every
/// other client, and are then cached in this client's L1. When L2 is unreachable,
/// L1 keeps serving until entries expire, `get_or_load` calls the loader, and the
/// client reconnects in the background, clearing L1 once reconnected.
#[derive(Debug, Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    /// Starts a client and its background connection. It does not wait for the
    /// connection; see [`Client::wait_connected`]. Call it inside a Tokio runtime.
    #[must_use]
    pub fn start(config: ClientConfig) -> Self {
        let mut l1 = Cache::builder(config.l1_capacity);
        if let Some(ttl) = config.time_to_live {
            l1 = l1.time_to_live(ttl);
        }
        if let Some(after) = config.refresh_after {
            l1 = l1.refresh_after(after);
        }
        let (stop, stopped) = watch::channel(false);
        let inner = Arc::new(Inner {
            l1: l1.build(),
            coherence: Coherence::default(),
            link: Link::default(),
            metrics: Counters::default(),
            connected: watch::channel(false).0,
            stop,
            config: config.clone(),
        });
        tokio::spawn(connection::supervise(
            Arc::downgrade(&inner),
            config,
            stopped,
        ));
        Self { inner }
    }

    /// Waits until a connection to L2 is open. Returns `false` after `timeout`.
    pub async fn wait_connected(&self, timeout: Duration) -> bool {
        let mut connected = self.inner.connected.subscribe();
        tokio::time::timeout(timeout, connected.wait_for(|up| *up))
            .await
            .is_ok_and(|r| r.is_ok())
    }

    /// Reads a key from L1, or else from L2.
    ///
    /// # Errors
    ///
    /// Fails if the key is not in L1 and L2 cannot answer.
    pub async fn get(&self, key: &[u8]) -> Result<Option<Arc<[u8]>>, ClientError> {
        let inner = &self.inner;
        inner.metrics.inc(&inner.metrics.lookups);
        if let Some(cached) = inner.l1.get(key) {
            return Ok(Some(cached.value));
        }
        inner.metrics.inc(&inner.metrics.l1_misses);
        Ok(self.fetch(Arc::from(key)).await?.map(|found| found.value))
    }

    /// Returns the key's value from L1, else L2, else the loader.
    ///
    /// One loader runs per key at a time in this client. A value from the loader is
    /// written to L2 and cached. When L2 is unreachable the loader still runs, its
    /// value is cached in L1 only, and no L2 error reaches the caller.
    ///
    /// # Errors
    ///
    /// Returns the loader's error.
    pub async fn get_or_load<F, Fut, T, E>(
        &self,
        key: &[u8],
        load: F,
    ) -> Result<Arc<[u8]>, LoadError>
    where
        F: FnOnce(Arc<[u8]>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, E>> + Send + 'static,
        T: Into<Arc<[u8]>>,
        E: Into<Box<dyn Error + Send + Sync>> + 'static,
    {
        self.inner.metrics.inc(&self.inner.metrics.lookups);
        let client = self.clone();
        let load = move |key: Arc<[u8]>| async move {
            client.load_through(key, load).await.map(Loaded::Skip)
        };
        Ok(self
            .inner
            .l1
            .get_or_load_with(Arc::from(key), load)
            .await?
            .value)
    }

    /// Writes a value to L2 with a TTL (`None` for the client's default) and caches
    /// it. Returns the new version.
    ///
    /// # Errors
    ///
    /// Fails if L2 is unreachable or refuses the write, for example because the
    /// value is too large.
    pub async fn set(
        &self,
        key: &[u8],
        value: impl Into<Arc<[u8]>>,
        ttl: Option<Duration>,
    ) -> Result<u64, ClientError> {
        self.write(
            Arc::from(key),
            value.into(),
            ttl.or(self.inner.config.time_to_live),
        )
        .await
    }

    /// Deletes a key from L2 and L1. Returns whether L2 held it.
    ///
    /// # Errors
    ///
    /// Fails if L2 is unreachable.
    pub async fn delete(&self, key: &[u8]) -> Result<bool, ClientError> {
        let inner = &self.inner;
        let reply = self.call(&Frame::Del { key: key.to_vec() }).await?;
        // The server does not echo our own invalidation, so apply it here.
        inner.coherence.invalidate(
            &inner.l1,
            key,
            if reply.status == Status::Ok {
                reply.version
            } else {
                u64::MAX
            },
        );
        Ok(reply.status == Status::Ok)
    }

    /// Returns the key's value if L1 holds it, without asking L2.
    #[must_use]
    pub fn cached(&self, key: &[u8]) -> Option<Arc<[u8]>> {
        self.inner.l1.get(key).map(|found| found.value)
    }

    /// Returns the number of L1 entries.
    #[must_use]
    pub fn l1_entry_count(&self) -> usize {
        self.inner.l1.entry_count()
    }

    /// Returns the L1 bytes in use, including per-entry overhead.
    #[must_use]
    pub fn l1_weighted_size(&self) -> u64 {
        self.inner.l1.weighted_size()
    }

    /// Returns a snapshot of the client's counters.
    #[must_use]
    pub fn metrics(&self) -> ClientMetrics {
        let m = &self.inner.metrics;
        let get = |c: &AtomicU64| c.load(Ordering::Relaxed);
        let lookups = get(&m.lookups);
        let l1_misses = get(&m.l1_misses);
        ClientMetrics {
            l1_hits: lookups.saturating_sub(l1_misses),
            l1_misses,
            l2_hits: get(&m.l2_hits),
            l2_misses: get(&m.l2_misses),
            l2_errors: get(&m.l2_errors),
            loader_calls: get(&m.loader_calls),
            invalidations: get(&m.invalidations),
            resets: get(&m.resets),
            reconnects: get(&m.reconnects),
            connected: *self.inner.connected.borrow(),
        }
    }

    /// Reads from L2 and caches the value unless an invalidation overtook it.
    async fn fetch(&self, key: Arc<[u8]>) -> Result<Option<Versioned>, ClientError> {
        let inner = &self.inner;
        let generation = inner.coherence.begin(&key);
        let reply = self.call(&Frame::Get { key: key.to_vec() }).await;
        let found = match reply {
            Ok(Reply {
                status: Status::Ok,
                version,
                ttl_ms,
                value,
            }) => {
                inner.metrics.inc(&inner.metrics.l2_hits);
                let found = Versioned {
                    value: Arc::from(value),
                    version,
                };
                inner.coherence.finish(
                    &inner.l1,
                    &key,
                    generation,
                    Some((&found, self.l1_ttl(ttl_ms))),
                );
                Ok(Some(found))
            }
            Ok(_) => {
                inner.metrics.inc(&inner.metrics.l2_misses);
                Ok(None)
            }
            Err(error) => Err(error),
        };
        if !matches!(found, Ok(Some(_))) {
            inner.coherence.finish(&inner.l1, &key, generation, None);
        }
        found
    }

    async fn load_through<F, Fut, T, E>(
        &self,
        key: Arc<[u8]>,
        load: F,
    ) -> Result<Versioned, LoadError>
    where
        F: FnOnce(Arc<[u8]>) -> Fut,
        Fut: Future<Output = Result<T, E>>,
        T: Into<Arc<[u8]>>,
        E: Into<Box<dyn Error + Send + Sync>>,
    {
        let inner = &self.inner;
        inner.metrics.inc(&inner.metrics.l1_misses);
        if let Ok(Some(found)) = self.fetch(key.clone()).await {
            return Ok(found);
        }
        // Registered before the loader runs, so an invalidation during it is seen.
        let generation = inner.coherence.begin(&key);
        inner.metrics.inc(&inner.metrics.loader_calls);
        let loaded = match load(key.clone()).await {
            Ok(value) => value.into(),
            Err(error) => {
                inner.coherence.finish(&inner.l1, &key, generation, None);
                return Err(LoadError::new(error));
            }
        };
        let ttl = inner.config.time_to_live;
        let value = match self.write(key.clone(), loaded.clone(), ttl).await {
            Ok(version) => {
                inner.coherence.finish(&inner.l1, &key, generation, None);
                Versioned {
                    value: loaded,
                    version,
                }
            }
            Err(_) => {
                let local = Versioned {
                    value: loaded,
                    version: 0,
                };
                inner
                    .coherence
                    .finish(&inner.l1, &key, generation, Some((&local, ttl)));
                local
            }
        };
        Ok(value)
    }

    async fn write(
        &self,
        key: Arc<[u8]>,
        value: Arc<[u8]>,
        ttl: Option<Duration>,
    ) -> Result<u64, ClientError> {
        let inner = &self.inner;
        let ttl_ms = ttl.map_or(0, |ttl| {
            u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX).max(1)
        });
        let generation = inner.coherence.begin(&key);
        let frame = Frame::Set {
            key: key.to_vec(),
            value: value.to_vec(),
            ttl_ms,
        };
        match self.call(&frame).await {
            Ok(reply) => {
                let written = Versioned {
                    value,
                    version: reply.version,
                };
                inner
                    .coherence
                    .finish(&inner.l1, &key, generation, Some((&written, ttl)));
                Ok(reply.version)
            }
            Err(error) => {
                inner.coherence.finish(&inner.l1, &key, generation, None);
                Err(error)
            }
        }
    }

    async fn call(&self, frame: &Frame) -> Result<Reply, ClientError> {
        let inner = &self.inner;
        let answer = inner
            .link
            .request(frame, inner.config.request_timeout)
            .await;
        let result = match answer {
            Ok(Frame::Reply(reply)) => Ok(reply),
            Ok(Frame::Error { code, message }) => Err(ClientError::Server {
                code: code.0,
                message,
            }),
            Ok(other) => Err(ClientError::Invalid(format!("unexpected {other:?}"))),
            Err(error) => Err(error),
        };
        if result.is_err() {
            inner.metrics.inc(&inner.metrics.l2_errors);
        }
        result
    }

    /// L1 keeps an entry no longer than L2 does, nor than the client's own TTL.
    fn l1_ttl(&self, l2_ttl_ms: u64) -> Option<Duration> {
        let l2 = (l2_ttl_ms > 0).then(|| Duration::from_millis(l2_ttl_ms));
        match (l2, self.inner.config.time_to_live) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}
