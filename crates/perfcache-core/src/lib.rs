//! Building blocks shared by the perfcache L1 cache and, later, the L2 server.

pub mod policy;
pub mod sketch;

pub use policy::Policy;
pub use sketch::FrequencySketch;
