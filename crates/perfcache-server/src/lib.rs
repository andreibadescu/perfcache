//! The perfcache L2 server.
//!
//! One node owns every slot. Entries carry versions from a global counter, and
//! every write pushes `(key, version)` to the other connections that asked for
//! invalidations, so their L1 caches drop stale copies.

pub mod config;
mod http;
pub mod log;
pub mod metrics;
pub mod server;
pub mod store;

pub use config::{Config, ConfigError};
pub use server::{Server, State};
