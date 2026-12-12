//! Scenarios for stale-while-revalidate.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use perfcache::{Cache, ManualClock};
use tokio::sync::Notify;
use tokio::task::JoinSet;

type Shared = Cache<String, Arc<str>>;

/// Refresh after 1 s, expire after 10 s, on a manual clock.
fn cache(clock: &Arc<ManualClock>) -> Shared {
    Cache::builder(1 << 20)
        .clock(clock.clone())
        .refresh_after(Duration::from_secs(1))
        .time_to_live(Duration::from_secs(10))
        .build()
}

async fn load_value(cache: &Shared, value: &'static str) {
    let loaded = cache.get_or_load("k".to_owned(), move |_| async move {
        Ok::<_, std::io::Error>(Arc::from(value))
    });
    assert_eq!(loaded.await.as_deref().ok(), Some(value));
}

async fn eventually(cache: &Shared, expected: &str) {
    for _ in 0..500 {
        if cache.get("k").as_deref() == Some(expected) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the cache never held {expected:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stale_value_is_served_during_refresh() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    load_value(&cache, "old").await;
    clock.advance(Duration::from_secs(2));

    let loads = Arc::new(AtomicUsize::new(0));
    let gate = Arc::new(Notify::new());
    let mut tasks = JoinSet::new();
    for _ in 0..100 {
        let (cache, loads, gate) = (cache.clone(), loads.clone(), gate.clone());
        tasks.spawn(async move {
            cache
                .get_or_load("k".to_owned(), |_| async move {
                    loads.fetch_add(1, Ordering::SeqCst);
                    gate.notified().await;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    Ok::<_, std::io::Error>(Arc::from("new"))
                })
                .await
        });
    }
    // The loader is still held at the gate, so finishing proves nobody waited for it.
    let results = tokio::time::timeout(Duration::from_secs(5), tasks.join_all())
        .await
        .expect("readers waited for the loader");
    assert_eq!(results.len(), 100);
    assert!(results.iter().all(|r| r.as_deref().ok() == Some("old")));

    gate.notify_one();
    eventually(&cache, "new").await;
    assert_eq!(loads.load(Ordering::SeqCst), 1, "the loader runs once");
    load_value(&cache, "new").await;
}

#[tokio::test]
async fn failed_refresh_keeps_the_stale_value_and_retries() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    load_value(&cache, "old").await;
    clock.advance(Duration::from_secs(2));
    let stale = cache.get_or_load("k".to_owned(), |_| async {
        Err::<Arc<str>, _>(std::io::Error::other("down"))
    });
    assert_eq!(stale.await.as_deref().ok(), Some("old"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        cache.get("k").as_deref(),
        Some("old"),
        "a failed refresh keeps the stale value"
    );
    // The next stale read starts another refresh.
    let retry = cache.get_or_load("k".to_owned(), |_| async {
        Ok::<_, std::io::Error>(Arc::from("new"))
    });
    assert!(retry.await.is_ok());
    eventually(&cache, "new").await;
}

#[tokio::test]
async fn expired_value_is_loaded_not_served() {
    let clock = Arc::new(ManualClock::new());
    let cache = cache(&clock);
    load_value(&cache, "old").await;
    clock.advance(Duration::from_secs(10));
    load_value(&cache, "new").await;
}

#[tokio::test]
async fn refresh_time_after_expiry_has_no_stale_window() {
    let clock = Arc::new(ManualClock::new());
    let cache: Shared = Cache::builder(1 << 20)
        .clock(clock.clone())
        .refresh_after(Duration::from_secs(20))
        .time_to_live(Duration::from_secs(10))
        .build();
    load_value(&cache, "old").await;
    clock.advance(Duration::from_secs(9));
    let fresh = cache.get_or_load("k".to_owned(), |_| async {
        Err::<Arc<str>, _>(std::io::Error::other("not called"))
    });
    assert_eq!(fresh.await.as_deref().ok(), Some("old"));
    tokio::time::sleep(Duration::from_millis(50)).await;
    clock.advance(Duration::from_secs(1));
    load_value(&cache, "new").await;
}
