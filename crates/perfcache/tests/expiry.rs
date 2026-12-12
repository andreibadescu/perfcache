//! Scenarios for time-to-live expiry.

use std::sync::Arc;
use std::time::Duration;

use perfcache::{Cache, ManualClock};

fn cache(clock: &Arc<ManualClock>) -> Cache<String, Vec<u8>> {
    Cache::builder(1 << 20).clock(clock.clone()).build()
}

#[test]
fn expired_entry_is_not_served() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    assert!(cache.insert_with_ttl("k".into(), b"v".to_vec(), Duration::from_millis(50)));
    clock.advance(Duration::from_millis(49));
    assert_eq!(cache.get("k"), Some(b"v".to_vec()));
    clock.advance(Duration::from_millis(11));
    assert_eq!(cache.get("k"), None);
    assert_eq!(cache.entry_count(), 0, "the expired entry is removed");
    assert_eq!(cache.weighted_size(), 0);
}

#[test]
fn entry_expires_exactly_at_its_ttl() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    cache.insert_with_ttl("k".into(), b"v".to_vec(), Duration::from_millis(50));
    clock.advance(Duration::from_millis(50));
    assert_eq!(cache.get("k"), None);
}

#[test]
fn default_ttl_applies_and_rewrites_restart_it() {
    let clock = Arc::new(ManualClock::new());
    let cache: Cache<String, Vec<u8>> = Cache::builder(1 << 20)
        .clock(clock.clone())
        .time_to_live(Duration::from_secs(1))
        .build();
    cache.insert("k".into(), b"1".to_vec());
    clock.advance(Duration::from_millis(900));
    cache.insert("k".into(), b"2".to_vec());
    clock.advance(Duration::from_millis(900));
    assert_eq!(cache.get("k"), Some(b"2".to_vec()));
    clock.advance(Duration::from_millis(100));
    assert_eq!(cache.get("k"), None);
}

#[test]
fn entries_without_ttl_never_expire() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    cache.insert("k".into(), b"v".to_vec());
    clock.advance(Duration::from_secs(10 * 365 * 24 * 3600));
    assert_eq!(cache.get("k"), Some(b"v".to_vec()));
}

#[test]
fn huge_ttl_saturates_instead_of_wrapping() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    clock.advance(Duration::from_secs(1));
    cache.insert_with_ttl("k".into(), b"v".to_vec(), Duration::MAX);
    assert_eq!(cache.get("k"), Some(b"v".to_vec()));
}
