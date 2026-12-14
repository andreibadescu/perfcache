//! Scenarios for coherence between client L1 caches through a real L2 server.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers fail the test on any setup error"
)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use perfcache::{Client, ClientConfig, ClientError};
use perfcache_core::protocol::{DEFAULT_MAX_FRAME, ErrorCode, Frame, Status, decode};
use perfcache_server::{Config, Server};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

fn server_config(listen: SocketAddr) -> Config {
    Config {
        listen,
        http_listen: "127.0.0.1:0".parse().unwrap(),
        memory_limit: 256 << 20,
        max_value_size: 64 * 1024,
        shards: 16,
        ..Config::default()
    }
}

async fn server() -> Server {
    Server::start(server_config("127.0.0.1:0".parse().unwrap()))
        .await
        .unwrap()
}

async fn client(addr: SocketAddr, ttl: Option<Duration>) -> Client {
    let client = Client::start(ClientConfig {
        time_to_live: ttl,
        ..ClientConfig::new(addr.to_string())
    });
    assert!(
        client.wait_connected(Duration::from_secs(5)).await,
        "client connects"
    );
    client
}

async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    let start = Instant::now();
    while !check() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A TCP proxy between one client and the server that can hold back GET replies
/// or stop reading from the server.
struct Proxy {
    addr: SocketAddr,
    delay_gets: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
}

impl Proxy {
    async fn start(upstream: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (delay_gets, paused) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let (delay, pause) = (delay_gets.clone(), paused.clone());
        tokio::spawn(async move {
            while let Ok((downstream, _)) = listener.accept().await {
                let upstream = TcpStream::connect(upstream).await.unwrap();
                let (mut from_client, to_client) = downstream.into_split();
                let (mut from_server, mut to_server) = upstream.into_split();
                let (delay, pause) = (delay.clone(), pause.clone());
                tokio::spawn(async move {
                    let _ = tokio::io::copy(&mut from_client, &mut to_server).await;
                    let _ = to_server.shutdown().await;
                });
                tokio::spawn(async move {
                    let to_client = Arc::new(Mutex::new(to_client));
                    let mut buffer = Vec::new();
                    loop {
                        while pause.load(Ordering::Acquire) {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                        let mut chunk = vec![0u8; 64 * 1024];
                        match from_server.read(&mut chunk).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                        }
                        while let Ok(Some(decoded)) = decode(&buffer, DEFAULT_MAX_FRAME) {
                            let bytes: Vec<u8> = buffer.drain(..decoded.len).collect();
                            let held = delay.load(Ordering::Acquire)
                                && matches!(&decoded.frame, Frame::Reply(r) if r.status == Status::Ok && !r.value.is_empty());
                            let to_client = to_client.clone();
                            if held {
                                tokio::spawn(async move {
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                    let _ = to_client.lock().await.write_all(&bytes).await;
                                });
                            } else if to_client.lock().await.write_all(&bytes).await.is_err() {
                                return;
                            }
                        }
                    }
                });
            }
        });
        Self {
            addr,
            delay_gets,
            paused,
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn write_on_one_instance_invalidates_the_others() {
    let server = server().await;
    let a = client(server.addr(), None).await;
    let b = client(server.addr(), None).await;
    a.set(b"profile", &b"0"[..], None).await.unwrap();
    let mut latencies = Vec::new();
    for round in 1..=500u32 {
        let old = (round - 1).to_string();
        // B holds the current value in L1.
        assert_eq!(
            b.get(b"profile").await.unwrap().as_deref(),
            Some(old.as_bytes())
        );
        assert_eq!(b.cached(b"profile").as_deref(), Some(old.as_bytes()));
        let new = round.to_string();
        let start = Instant::now();
        a.set(b"profile", new.as_bytes(), None).await.unwrap();
        loop {
            if b.get(b"profile").await.unwrap().as_deref() == Some(new.as_bytes()) {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(1),
                "B never saw round {round}"
            );
            tokio::task::yield_now().await;
        }
        latencies.push(start.elapsed());
    }
    latencies.sort();
    let at = |percent: usize| latencies[(latencies.len() - 1) * percent / 100];
    println!(
        "write to visibility on B over 500 writes: p50 {:?}, p99 {:?}, max {:?}; B received {} invalidations",
        at(50),
        at(99),
        latencies[latencies.len() - 1],
        b.metrics().invalidations
    );
    assert!(at(99) < Duration::from_millis(5), "p99 {:?}", at(99));
    assert!(b.metrics().invalidations >= 500);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn invalidation_racing_a_fetch_does_not_cache_stale_data() {
    let server = server().await;
    let proxy = Proxy::start(server.addr()).await;
    let a = client(server.addr(), None).await;
    let b = client(proxy.addr, None).await;
    a.set(b"k", &b"old"[..], None).await.unwrap();

    proxy.delay_gets.store(true, Ordering::Release);
    let slow_read = {
        let b = b.clone();
        tokio::spawn(async move { b.get(b"k").await })
    };
    tokio::time::sleep(Duration::from_millis(50)).await;
    a.set(b"k", &b"new"[..], None).await.unwrap();
    eventually("B receives the invalidation", || {
        b.metrics().invalidations >= 1
    })
    .await;

    let fetched = slow_read.await.unwrap().unwrap();
    assert_eq!(
        fetched.as_deref(),
        Some(&b"old"[..]),
        "the delayed reply carried the old value"
    );
    assert_eq!(
        b.cached(b"k"),
        None,
        "B did not keep the older fetched value"
    );
    proxy.delay_gets.store(false, Ordering::Release);
    assert_eq!(b.get(b"k").await.unwrap().as_deref(), Some(&b"new"[..]));
    assert_eq!(b.cached(b"k").as_deref(), Some(&b"new"[..]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn slow_subscriber_gets_a_full_reset() {
    let server = Server::start(Config {
        invalidation_queue: 100,
        ..server_config("127.0.0.1:0".parse().unwrap())
    })
    .await
    .unwrap();
    let proxy = Proxy::start(server.addr()).await;
    let a = client(server.addr(), None).await;
    let b = client(proxy.addr, None).await;
    b.set(b"held", &b"v"[..], None).await.unwrap();
    assert!(b.cached(b"held").is_some());

    proxy.paused.store(true, Ordering::Release);
    // Large keys fill the socket buffers quickly, so the server's queue for B grows.
    for i in 0..2_000u32 {
        let mut key = vec![b'x'; 16 * 1024];
        key[..4].copy_from_slice(&i.to_le_bytes());
        a.set(&key, &b"v"[..], None).await.unwrap();
    }
    eventually("the server sends a reset", || {
        server.state().metrics.resets_sent.load(Ordering::Relaxed) >= 1
    })
    .await;
    let resets = server.state().metrics.resets_sent.load(Ordering::Relaxed);
    assert_eq!(b.metrics().resets, 0);
    assert!(b.cached(b"held").is_some(), "B has not read anything yet");

    proxy.paused.store(false, Ordering::Release);
    eventually("B reads the resets", || b.metrics().resets == resets).await;
    assert_eq!(b.cached(b"held"), None, "B cleared its whole L1");
    assert_eq!(b.l1_entry_count(), 0);
    let metrics = b.metrics();
    println!(
        "{resets} resets for 2,000 writes with a queue limit of 100; B received {} invalidations",
        metrics.invalidations
    );
    assert!(
        metrics.invalidations < 2_000,
        "the queue was dropped, not delivered"
    );
    // One reset per overflow: the server queues no new reset until the last one is written.
    assert!(resets < 20, "{resets} resets");
    assert_eq!(
        server.state().metrics.resets_sent.load(Ordering::Relaxed),
        resets,
        "no reset after B caught up"
    );
    assert_eq!(
        b.get(b"held").await.unwrap().as_deref(),
        Some(&b"v"[..]),
        "B reloads from L2"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn outage_serves_l1_calls_loaders_and_reconnect_clears_l1() {
    let first = server().await;
    let addr = first.addr();
    let ttl = Duration::from_millis(1_500);
    let b = client(addr, Some(ttl)).await;
    b.set(b"cached", &b"v"[..], None).await.unwrap();
    let written = Instant::now();

    // L1 keeps serving during an L2 outage.
    first.shutdown();
    assert!(first.wait().await);
    eventually("B notices the outage", || !b.metrics().connected).await;
    while written.elapsed() < ttl.saturating_sub(Duration::from_millis(300)) {
        assert_eq!(b.get(b"cached").await.unwrap().as_deref(), Some(&b"v"[..]));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    tokio::time::sleep(ttl.saturating_sub(written.elapsed()) + Duration::from_millis(50)).await;
    assert_eq!(
        b.get(b"cached").await,
        Err(ClientError::Unavailable),
        "after the TTL the value is gone"
    );

    // Misses go to the loader during an outage.
    let loads = Arc::new(AtomicUsize::new(0));
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..50 {
        let (b, loads) = (b.clone(), loads.clone());
        tasks.spawn(async move {
            b.get_or_load(b"fresh", move |_| async move {
                loads.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
                Ok::<_, std::io::Error>(b"loaded".to_vec())
            })
            .await
        });
    }
    let results = tasks.join_all().await;
    assert_eq!(loads.load(Ordering::SeqCst), 1, "the loader runs once");
    assert!(
        results
            .iter()
            .all(|r| r.as_deref().ok() == Some(&b"loaded"[..])),
        "no L2 error reaches the caller"
    );
    assert_eq!(b.cached(b"fresh").as_deref(), Some(&b"loaded"[..]));

    // Reconnect clears L1.
    let second = Server::start(server_config(addr)).await.unwrap();
    let restarted = Instant::now();
    eventually("B reconnects", || b.metrics().reconnects == 1).await;
    let took = restarted.elapsed();
    println!("reconnected {took:?} after the restart");
    assert!(
        took <= Duration::from_secs(2) + Duration::from_millis(500),
        "reconnect took {took:?}"
    );
    assert_eq!(b.l1_entry_count(), 0, "L1 cleared on reconnect");
    assert_eq!(
        b.get(b"fresh").await.unwrap(),
        None,
        "the new server is empty"
    );
    assert!(
        second
            .state()
            .metrics
            .connections_total
            .load(Ordering::Relaxed)
            >= 1
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn first_connection_after_a_cold_start_outage_clears_l1() {
    // A starts while nothing listens on its address, so its loads are cached in
    // L1 only, with version 0.
    let reserved = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let a_addr = reserved.local_addr().unwrap();
    drop(reserved);
    let a = Client::start(ClientConfig::new(a_addr.to_string()));
    let loaded = a
        .get_or_load(b"k", |_| async {
            Ok::<_, std::io::Error>(b"loaded".to_vec())
        })
        .await
        .unwrap();
    assert_eq!(&*loaded, b"loaded");
    assert!(!a.metrics().connected);

    // B overwrites the key before A has ever connected, so A never sees that
    // invalidation.
    let server = server().await;
    let b = client(server.addr(), None).await;
    b.set(b"k", &b"new"[..], None).await.unwrap();

    // Only now does A's address lead to the server.
    let listener = TcpListener::bind(a_addr).await.unwrap();
    let upstream = server.addr();
    tokio::spawn(async move {
        while let Ok((mut downstream, _)) = listener.accept().await {
            tokio::spawn(async move {
                if let Ok(mut up) = TcpStream::connect(upstream).await {
                    let _ = tokio::io::copy_bidirectional(&mut downstream, &mut up).await;
                }
            });
        }
    });
    assert!(a.wait_connected(Duration::from_secs(5)).await, "A connects");
    assert_eq!(
        a.cached(b"k"),
        None,
        "the version-0 copy is dropped on connect"
    );
    assert_eq!(a.get(b"k").await.unwrap().as_deref(), Some(&b"new"[..]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn connection_that_stops_answering_is_replaced() {
    let server = server().await;
    let proxy = Proxy::start(server.addr()).await;
    let b = client(proxy.addr, None).await;
    b.set(b"k", &b"v"[..], None).await.unwrap();
    assert!(b.cached(b"k").is_some());

    // The server stops answering but the socket stays open, as after a host crash.
    proxy.paused.store(true, Ordering::Release);
    let stalled = Instant::now();
    eventually("B notices the dead connection", || !b.metrics().connected).await;
    let noticed = stalled.elapsed();
    // One more PING may already be answered when the server stops, so allow two
    // heartbeat intervals plus the request timeout.
    assert!(
        noticed < Duration::from_millis(3_500),
        "noticed after {noticed:?}, heartbeat 1 s and timeout 1 s"
    );
    assert_eq!(
        b.cached(b"k").as_deref(),
        Some(&b"v"[..]),
        "L1 keeps serving"
    );

    proxy.paused.store(false, Ordering::Release);
    eventually("B reconnects", || b.metrics().reconnects == 1).await;
    assert_eq!(b.l1_entry_count(), 0, "L1 cleared on reconnect");
    assert_eq!(b.get(b"k").await.unwrap().as_deref(), Some(&b"v"[..]));
    println!("dead connection noticed after {noticed:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelled_reads_do_not_block_later_caching() {
    let server = server().await;
    let proxy = Proxy::start(server.addr()).await;
    let a = client(server.addr(), None).await;
    let b = client(proxy.addr, None).await;
    a.set(b"k", &b"v1"[..], None).await.unwrap();
    proxy.delay_gets.store(true, Ordering::Release);
    // Abandon reads while their replies are held back.
    for _ in 0..20 {
        assert!(
            tokio::time::timeout(Duration::from_millis(10), b.get(b"k"))
                .await
                .is_err()
        );
    }
    a.set(b"k", &b"v2"[..], None).await.unwrap();
    proxy.delay_gets.store(false, Ordering::Release);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(b.get(b"k").await.unwrap().as_deref(), Some(&b"v2"[..]));
    assert_eq!(
        b.cached(b"k").as_deref(),
        Some(&b"v2"[..]),
        "a fresh read is cached after abandoned ones"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn deleting_a_key_l2_no_longer_holds_invalidates_the_others() {
    let server = server().await;
    let a = client(server.addr(), None).await;
    let b = client(server.addr(), None).await;
    a.set(b"victim", &b"old"[..], None).await.unwrap();
    assert_eq!(
        b.get(b"victim").await.unwrap().as_deref(),
        Some(&b"old"[..])
    );
    assert!(b.cached(b"victim").is_some());
    // L2 loses the key without telling anyone, as an eviction does.
    server.state().store.delete(b"victim");
    assert!(!a.delete(b"victim").await.unwrap(), "L2 no longer held it");
    eventually("B drops its copy", || b.cached(b"victim").is_none()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn large_values_round_trip_through_the_client() {
    let server = Server::start(Config {
        memory_limit: 1 << 30,
        max_frame: 64 << 20,
        max_value_size: 32 << 20,
        ..server_config("127.0.0.1:0".parse().unwrap())
    })
    .await
    .unwrap();
    let a = client(server.addr(), None).await;
    let b = client(server.addr(), None).await;
    let value: Vec<u8> = (0..10_000_000u32).map(|i| (i % 251) as u8).collect();
    a.set(b"big", value.clone(), None).await.unwrap();
    let read = b.get(b"big").await.unwrap().expect("B reads the value");
    assert!(*read == value[..], "B gets the 10 MB value byte for byte");
    assert_eq!((a.metrics().reconnects, b.metrics().reconnects), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_oversized_write_is_refused_without_reconnecting() {
    let server = server().await;
    let a = client(server.addr(), None).await;
    a.set(b"kept", &b"v"[..], None).await.unwrap();
    let error = a
        .set(b"huge", vec![0u8; 9 << 20], None)
        .await
        .expect_err("a 9 MiB value is refused");
    assert!(
        matches!(error, ClientError::Server { code, .. } if code == ErrorCode::VALUE_TOO_LARGE.0),
        "{error:?}"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    let metrics = a.metrics();
    assert_eq!((metrics.reconnects, metrics.connected), (0, true));
    assert_eq!(
        a.cached(b"kept").as_deref(),
        Some(&b"v"[..]),
        "L1 keeps its entries"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refresh_calls_the_loader_and_updates_other_clients() {
    let server = server().await;
    let a = Client::start(ClientConfig {
        time_to_live: Some(Duration::from_secs(60)),
        refresh_after: Some(Duration::from_millis(200)),
        ..ClientConfig::new(server.addr().to_string())
    });
    assert!(a.wait_connected(Duration::from_secs(5)).await);
    let b = client(server.addr(), None).await;
    let source = Arc::new(std::sync::Mutex::new(b"v1".to_vec()));
    let loads = Arc::new(AtomicUsize::new(0));
    let loader = || {
        let (source, loads) = (source.clone(), loads.clone());
        move |_key: Arc<[u8]>| async move {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok::<_, std::io::Error>(source.lock().unwrap().clone())
        }
    };
    assert_eq!(&*a.get_or_load(b"profile", loader()).await.unwrap(), b"v1");
    assert_eq!(
        b.get(b"profile").await.unwrap().as_deref(),
        Some(&b"v1"[..])
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    *source.lock().unwrap() = b"v2".to_vec();
    assert_eq!(
        &*a.get_or_load(b"profile", loader()).await.unwrap(),
        b"v1",
        "a stale read returns at once"
    );
    eventually("the background refresh", || {
        loads.load(Ordering::SeqCst) == 2
    })
    .await;
    eventually("A holds the new value", || {
        a.cached(b"profile").as_deref() == Some(&b"v2"[..])
    })
    .await;
    eventually("B drops the old value", || b.cached(b"profile").is_none()).await;
    assert_eq!(
        b.get(b"profile").await.unwrap().as_deref(),
        Some(&b"v2"[..])
    );
    assert_eq!(loads.load(Ordering::SeqCst), 2, "one load per refresh");
}

/// Loads `key` through `client`, counting loads, with the loader's value in `source`.
fn counting_loader(
    source: &Arc<std::sync::Mutex<Vec<u8>>>,
    loads: &Arc<AtomicUsize>,
) -> impl FnOnce(Arc<[u8]>) -> std::future::Ready<Result<Vec<u8>, std::io::Error>> + use<> {
    let (source, loads) = (source.clone(), loads.clone());
    move |_key| {
        loads.fetch_add(1, Ordering::SeqCst);
        std::future::ready(Ok(source.lock().unwrap().clone()))
    }
}

/// Refreshes a stale key whose new value L2 cannot take, through `fail`, and
/// checks that one load serves every later read.
async fn refresh_keeps_value_when_l2_write_fails(new: Vec<u8>, fail: impl AsyncFnOnce(&Server)) {
    let server = server().await;
    let a = Client::start(ClientConfig {
        time_to_live: Some(Duration::from_secs(60)),
        refresh_after: Some(Duration::from_millis(200)),
        ..ClientConfig::new(server.addr().to_string())
    });
    assert!(a.wait_connected(Duration::from_secs(5)).await);
    let source = Arc::new(std::sync::Mutex::new(b"v1".to_vec()));
    let loads = Arc::new(AtomicUsize::new(0));
    a.get_or_load(b"report", counting_loader(&source, &loads))
        .await
        .unwrap();
    fail(&server).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    source.lock().unwrap().clone_from(&new);
    let mut last = Arc::from(&b""[..]);
    // 20 reads within 100 ms, less than one refresh period.
    for _ in 0..20 {
        last = a
            .get_or_load(b"report", counting_loader(&source, &loads))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(
        loads.load(Ordering::SeqCst),
        2,
        "one load, then one refresh"
    );
    assert!(*last == new[..], "later reads return the refreshed value");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refresh_whose_write_is_refused_keeps_the_loaded_value() {
    // The server accepts 64 KiB values; the refreshed value is 100 KB.
    refresh_keeps_value_when_l2_write_fails(vec![b'x'; 100_000], async |_| {}).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refresh_during_an_outage_keeps_the_loaded_value() {
    refresh_keeps_value_when_l2_write_fails(b"v2".to_vec(), async |server: &Server| {
        server.shutdown();
        tokio::time::sleep(Duration::from_millis(400)).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_refresh_does_not_overwrite_a_newer_write() {
    let server = server().await;
    let a = Client::start(ClientConfig {
        time_to_live: Some(Duration::from_secs(60)),
        refresh_after: Some(Duration::from_millis(200)),
        ..ClientConfig::new(server.addr().to_string())
    });
    assert!(a.wait_connected(Duration::from_secs(5)).await);
    let loads = Arc::new(AtomicUsize::new(0));
    let slow_and_too_large = |loads: Arc<AtomicUsize>| {
        move |_key: Arc<[u8]>| async move {
            // The first load fits; the refresh's 100 KB value, after 300 ms, does not.
            if loads.fetch_add(1, Ordering::SeqCst) == 0 {
                return Ok::<_, std::io::Error>(b"v1".to_vec());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
            Ok(vec![b'x'; 100_000])
        }
    };
    a.get_or_load(b"doc", slow_and_too_large(loads.clone()))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    a.get_or_load(b"doc", slow_and_too_large(loads.clone()))
        .await
        .unwrap();
    // While the refresh's loader runs, this client writes a newer value.
    tokio::time::sleep(Duration::from_millis(50)).await;
    a.set(b"doc", &b"D3"[..], None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(loads.load(Ordering::SeqCst), 2, "the refresh ran");
    assert_eq!(
        a.cached(b"doc").as_deref(),
        Some(&b"D3"[..]),
        "the newer write stays"
    );
}
