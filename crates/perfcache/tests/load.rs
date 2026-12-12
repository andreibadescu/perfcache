//! Scenarios for one load per key.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use perfcache::{Cache, LoadError};
use tokio::sync::Notify;
use tokio::task::JoinSet;

type Shared = Cache<String, Arc<str>>;

fn cache() -> Shared {
    Cache::builder(1 << 20).build()
}

/// Fails the test instead of hanging when a waiter is never woken.
async fn within_five_seconds<T>(future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), future)
        .await
        .expect("timed out after 5 s")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_misses_trigger_one_load() {
    let cache = cache();
    let loads = Arc::new(AtomicUsize::new(0));
    let mut tasks = JoinSet::new();
    for _ in 0..1_000 {
        let (cache, loads) = (cache.clone(), loads.clone());
        tasks.spawn(async move {
            cache
                .get_or_load("k".to_owned(), |key| async move {
                    loads.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    Ok::<_, std::io::Error>(Arc::from(format!("value of {key}")))
                })
                .await
        });
    }
    let results = within_five_seconds(tasks.join_all()).await;
    assert_eq!(loads.load(Ordering::SeqCst), 1, "loader runs exactly once");
    assert_eq!(results.len(), 1_000);
    assert!(
        results
            .iter()
            .all(|r| r.as_deref().ok() == Some("value of k"))
    );
    assert_eq!(cache.get("k").as_deref(), Some("value of k"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn loader_failure_reaches_every_waiter() {
    let cache = cache();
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
                    Err::<Arc<str>, _>(std::io::Error::other("source down"))
                })
                .await
        });
    }
    // Give every task time to join the load before it fails.
    tokio::time::sleep(Duration::from_millis(200)).await;
    gate.notify_one();
    let results: Vec<Result<Arc<str>, LoadError>> = within_five_seconds(tasks.join_all()).await;
    assert_eq!(loads.load(Ordering::SeqCst), 1);
    assert_eq!(results.len(), 100);
    for result in &results {
        assert_eq!(
            result.as_ref().unwrap_err().inner().to_string(),
            "source down"
        );
    }
    assert_eq!(cache.entry_count(), 0, "nothing is cached");

    let counter = loads.clone();
    let retry = cache
        .get_or_load("k".to_owned(), |_| async move {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok::<_, std::io::Error>(Arc::from("recovered"))
        })
        .await;
    assert_eq!(retry.as_deref().ok(), Some("recovered"));
    assert_eq!(
        loads.load(Ordering::SeqCst),
        2,
        "the next call runs the loader again"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiter_takes_over_when_the_leader_is_cancelled() {
    let cache = cache();
    let loads = Arc::new(AtomicUsize::new(0));
    let leader = {
        let (cache, loads) = (cache.clone(), loads.clone());
        tokio::spawn(async move {
            cache
                .get_or_load("k".to_owned(), |_| async move {
                    loads.fetch_add(1, Ordering::SeqCst);
                    std::future::pending::<Result<Arc<str>, std::io::Error>>().await
                })
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    let waiter = {
        let (cache, loads) = (cache.clone(), loads.clone());
        tokio::spawn(async move {
            cache
                .get_or_load("k".to_owned(), |_| async move {
                    loads.fetch_add(1, Ordering::SeqCst);
                    Ok::<_, std::io::Error>(Arc::from("second"))
                })
                .await
        })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !waiter.is_finished(),
        "the waiter waits for the running load"
    );
    leader.abort();
    let value = tokio::time::timeout(Duration::from_secs(5), waiter)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(value.as_deref().ok(), Some("second"));
    assert_eq!(loads.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn hit_does_not_call_the_loader() {
    let cache = cache();
    cache.insert("k".to_owned(), Arc::from("cached"));
    let value = cache
        .get_or_load("k".to_owned(), |_| async {
            Err::<Arc<str>, _>(std::io::Error::other("called"))
        })
        .await;
    assert_eq!(value.as_deref().ok(), Some("cached"));
}
