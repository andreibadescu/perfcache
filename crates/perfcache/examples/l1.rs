//! L1 cache example: 1,000 concurrent misses share one load, then reads are hits.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use perfcache::Cache;

#[tokio::main]
async fn main() {
    // At most 64 MiB of entries, refreshed in the background after 30 s, expired after 5 min.
    let cache: Cache<String, Arc<str>> = Cache::builder(64 << 20)
        .refresh_after(Duration::from_secs(30))
        .time_to_live(Duration::from_secs(300))
        .build();
    let loads = Arc::new(AtomicUsize::new(0));

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..1_000 {
        let (cache, loads) = (cache.clone(), loads.clone());
        tasks.spawn(async move {
            let load = move |key: String| async move {
                loads.fetch_add(1, Ordering::Relaxed);
                tokio::time::sleep(Duration::from_millis(20)).await; // a slow database
                Ok::<_, std::io::Error>(Arc::from(format!("profile of {key}")))
            };
            cache.get_or_load("user:42".to_owned(), load).await
        });
    }
    let results = tasks.join_all().await;
    let ok = results.iter().filter(|r| r.is_ok()).count();
    println!(
        "{ok} callers got a value from {} load",
        loads.load(Ordering::Relaxed)
    );

    let start = Instant::now();
    let value = cache.get("user:42");
    println!("hit {value:?} in {:?}", start.elapsed());
    println!(
        "{} entry, {} of {} bytes used",
        cache.entry_count(),
        cache.weighted_size(),
        cache.capacity()
    );
}
