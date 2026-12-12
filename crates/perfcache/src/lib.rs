//! A two-tier cache: a bounded in-process L1 in front of a shared L2 server.
//!
//! This crate provides the L1 [`Cache`]: sharded, bounded by bytes, with
//! W-TinyLFU eviction from [`perfcache_core`].

mod buffer;
mod cache;
mod clock;
mod error;
mod load;
mod shard;
mod weigh;

pub use cache::{Cache, CacheBuilder};
pub use clock::{Clock, ManualClock, SystemClock};
pub use error::LoadError;
pub use weigh::Weigh;
