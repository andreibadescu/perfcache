//! A two-tier cache: a bounded in-process L1 in front of a shared L2 server.
//!
//! [`Cache`] is the L1: sharded, bounded by bytes, with W-TinyLFU eviction from
//! [`perfcache_core`]. [`Client`] puts an L1 in front of a `perfcache-server` and
//! keeps it coherent through the invalidations the server pushes.

mod buffer;
mod cache;
mod client;
mod clock;
mod error;
mod load;
mod shard;
mod weigh;

pub use cache::{Cache, CacheBuilder, Loaded};
pub use client::{Client, ClientConfig, ClientError, ClientMetrics};
pub use clock::{Clock, ManualClock, SystemClock};
pub use error::LoadError;
pub use weigh::Weigh;
