//! Scenarios for the L2 server's protocol, limits and memory.

mod common;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{Process, Raw, config, http_get, metric};
use perfcache_core::protocol::{ErrorCode, Frame, Reply, Status};
use perfcache_server::Server;

fn set(key: &[u8], value: &[u8], ttl_ms: u64) -> Frame {
    Frame::Set {
        key: key.to_vec(),
        value: value.to_vec(),
        ttl_ms,
    }
}

fn reply(frame: Frame) -> Reply {
    match frame {
        Frame::Reply(reply) => reply,
        other => panic!("expected a reply, got {other:?}"),
    }
}

#[tokio::test]
async fn stored_value_round_trips() {
    let server = Server::start(config()).await.unwrap();
    let mut client = Raw::ready(server.addr(), false).await;
    let written = reply(
        client
            .call(2, &set(b"user:1", b"\x00\xffbinary", 60_000))
            .await,
    );
    assert_eq!(written.status, Status::Ok);
    let read = reply(
        client
            .call(
                3,
                &Frame::Get {
                    key: b"user:1".to_vec(),
                },
            )
            .await,
    );
    assert_eq!(read.value, b"\x00\xffbinary");
    assert_eq!(read.version, written.version);
    assert!(
        read.ttl_ms <= 60_000 && read.ttl_ms > 59_000,
        "remaining ttl {}",
        read.ttl_ms
    );
    let missing = reply(
        client
            .call(
                4,
                &Frame::Get {
                    key: b"user:2".to_vec(),
                },
            )
            .await,
    );
    assert_eq!((missing.status, missing.version), (Status::NotFound, 0));
}

#[tokio::test]
async fn incompatible_client_version_is_refused() {
    let server = Server::start(config()).await.unwrap();
    let mut client = Raw::connect(server.addr()).await;
    let refusal = client
        .call(
            1,
            &Frame::Hello {
                version: 99,
                wants_invalidations: false,
            },
        )
        .await;
    let Frame::Error { code, message } = refusal else {
        panic!("expected an error, got {refusal:?}")
    };
    assert_eq!(code, ErrorCode::UNSUPPORTED_VERSION);
    assert!(message.contains("supported versions: 1"), "{message}");
    assert!(
        client.recv().await.is_none(),
        "the server closes the connection"
    );
}

#[tokio::test]
async fn requests_before_hello_are_refused() {
    let server = Server::start(config()).await.unwrap();
    let mut client = Raw::connect(server.addr()).await;
    let refusal = client.call(1, &Frame::Ping).await;
    assert!(matches!(
        refusal,
        Frame::Error {
            code: ErrorCode::HANDSHAKE_REQUIRED,
            ..
        }
    ));
    assert!(client.recv().await.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pipelined_requests_are_all_answered() {
    let server = Server::start(config()).await.unwrap();
    let mut client = Raw::ready(server.addr(), false).await;
    let mut model: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    let mut expected: HashMap<u32, (Status, Option<Vec<u8>>)> = HashMap::new();
    let mut stream = Vec::new();
    for id in 10..10_010u32 {
        let key = format!("k{}", id % 97).into_bytes();
        let frame = match id % 3 {
            0 => {
                let value = format!("v{id}").into_bytes();
                model.insert(key.clone(), value.clone());
                expected.insert(id, (Status::Ok, None));
                Frame::Set {
                    key,
                    value,
                    ttl_ms: 0,
                }
            }
            1 => {
                let found = model.get(&key).cloned();
                let status = if found.is_some() {
                    Status::Ok
                } else {
                    Status::NotFound
                };
                expected.insert(id, (status, Some(found.unwrap_or_default())));
                Frame::Get { key }
            }
            _ => {
                let status = if model.remove(&key).is_some() {
                    Status::Ok
                } else {
                    Status::NotFound
                };
                expected.insert(id, (status, None));
                Frame::Del { key }
            }
        };
        perfcache_core::protocol::encode(id, &frame, &mut stream).unwrap();
    }
    client.send_bytes(&stream).await;
    let mut seen = HashMap::new();
    while seen.len() < 10_000 {
        let decoded = client.recv().await.expect("reply");
        let reply = reply(decoded.frame);
        assert!(
            seen.insert(decoded.request_id, ()).is_none(),
            "duplicate reply for {}",
            decoded.request_id
        );
        let (status, value) = &expected[&decoded.request_id];
        assert_eq!(reply.status, *status, "request {}", decoded.request_id);
        if let Some(value) = value {
            assert_eq!(&reply.value, value, "request {}", decoded.request_id);
        }
    }
    let ping = reply(client.call(1, &Frame::Ping).await);
    assert_eq!(
        ping.status,
        Status::Ok,
        "exactly one reply per request, nothing extra queued"
    );
}

#[tokio::test]
async fn oversized_value_is_rejected() {
    let server = Server::start(config()).await.unwrap();
    let mut client = Raw::ready(server.addr(), false).await;
    let refusal = client
        .call(2, &set(b"big", &vec![0; 64 * 1024 + 1], 0))
        .await;
    let Frame::Error { code, message } = refusal else {
        panic!("expected an error, got {refusal:?}")
    };
    assert_eq!(code, ErrorCode::VALUE_TOO_LARGE);
    assert!(message.contains("65537"), "{message}");
    assert_eq!(
        reply(client.call(3, &Frame::Ping).await).status,
        Status::Ok,
        "the connection stays open"
    );
    let (_, body) = http_get(server.http_addr(), "/metrics").await;
    assert_eq!(metric(&body, "perfcache_value_too_large_total"), 1);
}

#[test]
fn malformed_frame_closes_only_that_connection() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&[]);
    runtime.block_on(async {
        let mut healthy = Raw::ready(process.addr, true).await;
        let mut bad = Raw::ready(process.addr, false).await;
        bad.send_bytes(&[6, 0, 0, 0, 0x7E, 0, 1, 0, 0, 0]).await;
        let closing = bad.recv().await.expect("error frame");
        assert!(matches!(
            closing.frame,
            Frame::Error {
                code: ErrorCode::BAD_REQUEST,
                ..
            }
        ));
        assert!(bad.recv().await.is_none(), "the bad connection is closed");
        assert!(
            process
                .expect_log("unknown opcode 0x7e")
                .contains("closing after bad frame")
        );

        let mut huge = Raw::ready(process.addr, false).await;
        huge.send_bytes(&(64u32 << 20).to_le_bytes()).await;
        assert!(
            huge.recv()
                .await
                .is_some_and(|d| matches!(d.frame, Frame::Error { .. }))
        );
        assert!(huge.recv().await.is_none());
        assert!(
            process
                .expect_log("exceeds the limit")
                .contains("frame length 67108864")
        );

        assert_eq!(
            reply(healthy.call(5, &set(b"k", b"v", 0)).await).status,
            Status::Ok
        );
        assert_eq!(
            reply(healthy.call(6, &Frame::Get { key: b"k".to_vec() }).await).value,
            b"v"
        );
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn memory_limit_triggers_eviction() {
    let limit = 1 << 20;
    let server = Server::start(perfcache_server::Config {
        memory_limit: limit,
        max_value_size: 4096,
        ..config()
    })
    .await
    .unwrap();
    let state = server.state().clone();
    let done = Arc::new(AtomicBool::new(false));
    let sampler = {
        let (state, done) = (state.clone(), done.clone());
        tokio::spawn(async move {
            let mut samples = 0u64;
            while !done.load(Ordering::Acquire) {
                let size = state.store.accounted();
                assert!(size <= limit, "accounted size {size} exceeds limit {limit}");
                samples += 1;
                tokio::task::yield_now().await;
            }
            samples
        })
    };
    let mut writers = Vec::new();
    for writer in 0..4u32 {
        let addr = server.addr();
        writers.push(tokio::spawn(async move {
            let mut client = Raw::ready(addr, false).await;
            let mut written = 0u64;
            let mut id = 1;
            while written < 5 * limit / 4 {
                let key = format!("w{writer}:{id}").into_bytes();
                let value = vec![b'x'; 1000];
                written += (key.len() + value.len()) as u64;
                id += 1;
                let reply = reply(
                    client
                        .call(
                            id,
                            &Frame::Set {
                                key,
                                value,
                                ttl_ms: 0,
                            },
                        )
                        .await,
                );
                assert_eq!(reply.status, Status::Ok, "writes keep succeeding");
            }
            written
        }));
    }
    let mut written = 0;
    for writer in writers {
        written += writer.await.unwrap();
    }
    done.store(true, Ordering::Release);
    assert!(sampler.await.unwrap() > 0);
    assert!(written >= 5 * limit);
    let (status, body) = http_get(server.http_addr(), "/metrics").await;
    assert_eq!(status, 200);
    let evictions = metric(&body, "perfcache_evictions_total");
    let accounted = metric(&body, "perfcache_memory_bytes");
    let rejected = metric(&body, "perfcache_admission_rejections_total");
    println!(
        "wrote {written} bytes, {evictions} evictions, {rejected} refused by admission, {accounted} of {limit} bytes accounted"
    );
    assert!(evictions > 0);
    assert!(accounted <= limit && accounted > limit / 2);
}
