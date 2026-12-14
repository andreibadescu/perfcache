//! Scenarios that need `perfcache server` as a process: shutdown, configuration,
//! health, bad input and resource limits.

#[path = "../../perfcache-server/tests/common/mod.rs"]
mod common;
mod support;

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::process::Command;
use std::time::{Duration, Instant};

use common::{Raw, http_get, metric};
use perfcache_core::protocol::{
    Decoded, ErrorCode, Frame, PROTOCOL_VERSION, Reply, Status, decode, encode,
};
use support::{BIN, Process};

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

/// Encodes a `HELLO` followed by `frames`, numbered from 2.
fn hello_and(wants_invalidations: bool, frames: impl IntoIterator<Item = Frame>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let hello = Frame::Hello {
        version: PROTOCOL_VERSION,
        wants_invalidations,
    };
    encode(1, &hello, &mut bytes).expect("a valid HELLO");
    for (id, frame) in (2..).zip(frames) {
        encode(id, &frame, &mut bytes).expect("a valid frame");
    }
    bytes
}

const MIB: u64 = 1 << 20;

/// Frames read from a blocking stream.
struct Frames {
    stream: TcpStream,
    buffer: Vec<u8>,
}

impl Frames {
    fn next(&mut self) -> Decoded {
        loop {
            if let Some(decoded) = decode(&self.buffer, 64 << 20).expect("a valid frame") {
                self.buffer.drain(..decoded.len);
                return decoded;
            }
            let mut chunk = vec![0; 1 << 20];
            let n = self.stream.read(&mut chunk).expect("a frame in time");
            assert!(n > 0, "the server closed the connection");
            self.buffer.extend_from_slice(&chunk[..n]);
        }
    }
}

async fn answer_within_a_second(raw: &mut Raw) -> Option<Decoded> {
    tokio::time::timeout(Duration::from_secs(1), raw.recv())
        .await
        .expect("an answer within a second")
}

/// The 10-byte header of a frame with this opcode whose length field says 8 MiB.
fn header_of_8_mib_frame(opcode: u8) -> Vec<u8> {
    let mut header = (8u32 << 20).to_le_bytes().to_vec();
    header.extend_from_slice(&[opcode, 0, 2, 0, 0, 0]);
    header
}

#[test]
fn sigterm_drains_in_flight_requests() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut process = Process::start(&["--drain-timeout", "5s"]);
    let (addr, http_addr) = (process.addr, process.http_addr);
    let started = runtime.block_on(async {
        let mut client = Raw::ready(addr, true).await;
        let mut idle = Raw::ready(addr, false).await;
        let mut stream = Vec::new();
        for id in 1..=5_000u32 {
            let frame = if id % 2 == 0 {
                Frame::Set {
                    key: format!("k{id}").into_bytes(),
                    value: vec![b'v'; 200],
                    ttl_ms: 0,
                }
            } else {
                Frame::Get {
                    key: format!("k{}", id - 1).into_bytes(),
                }
            };
            encode(id, &frame, &mut stream).unwrap();
        }
        client.send_bytes(&stream).await;
        let started = Instant::now();
        process.signal("TERM");

        let mut answered = std::collections::HashSet::new();
        while let Some(decoded) = client.recv().await {
            if let Frame::Reply(reply) = decoded.frame {
                // Even ids are writes. Odd ids read the key written just before, except k0.
                if decoded.request_id % 2 == 0 || decoded.request_id > 1 {
                    assert_eq!(reply.status, Status::Ok, "request {}", decoded.request_id);
                }
                answered.insert(decoded.request_id);
            }
        }
        assert_eq!(
            answered.len(),
            5_000,
            "every in-flight request gets a reply"
        );
        assert!(idle.recv().await.is_none(), "idle connections are closed");
        started
    });
    let status = process.child.wait().unwrap();
    let elapsed = started.elapsed();
    println!("exited {status} after {elapsed:?}");
    assert!(status.success(), "exit status {status}");
    assert!(elapsed < Duration::from_secs(5), "exited after {elapsed:?}");
    assert!(
        TcpStream::connect(addr).is_err(),
        "new connections are refused"
    );
    assert!(TcpStream::connect(http_addr).is_err());
    process.expect_log("all connections drained");
}

#[test]
fn requests_arriving_during_the_drain_are_answered() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut process = Process::start(&["--drain-timeout", "5s"]);
    let (addr, http_addr) = (process.addr, process.http_addr);
    let signalled = runtime.block_on(async {
        let mut client = Raw::ready(addr, false).await;
        let mut idle = Raw::ready(addr, false).await;
        let mut halves = [Vec::new(), Vec::new()];
        for id in 1..=5_000u32 {
            let frame = if id % 2 == 0 {
                Frame::Set {
                    key: format!("k{id}").into_bytes(),
                    value: vec![b'v'; 200],
                    ttl_ms: 0,
                }
            } else {
                Frame::Get {
                    key: format!("k{}", id - 1).into_bytes(),
                }
            };
            encode(id, &frame, &mut halves[usize::from(id > 2_500)]).unwrap();
        }
        let mut answered = std::collections::HashSet::new();
        let mut record = |decoded: Decoded| {
            if let Frame::Reply(reply) = decoded.frame {
                // Even ids are writes. Odd ids read the key written just before, except k0.
                if decoded.request_id.is_multiple_of(2) || decoded.request_id > 1 {
                    assert_eq!(reply.status, Status::Ok, "request {}", decoded.request_id);
                }
                answered.insert(decoded.request_id);
            }
        };

        client.send_bytes(&halves[0]).await;
        for _ in 0..2_500 {
            record(client.recv().await.expect("a reply to the first half"));
        }
        process.signal("TERM");
        let signalled = Instant::now();
        // The second half leaves the client only after the drain has started and
        // the connection has had time to act on it.
        while http_get(http_addr, "/readyz").await.0 != 503 {
            assert!(
                signalled.elapsed() < Duration::from_secs(5),
                "/readyz never reported draining"
            );
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        client.send_bytes(&halves[1]).await;
        while let Some(decoded) = client.recv().await {
            record(decoded);
        }
        assert_eq!(
            answered.len(),
            5_000,
            "requests sent during the drain are answered"
        );

        assert!(idle.recv().await.is_none(), "idle connections are closed");
        let idle_closed = signalled.elapsed();
        assert!(
            idle_closed < Duration::from_secs(1),
            "idle connection closed after {idle_closed:?}"
        );
        signalled
    });
    let status = process.child.wait().unwrap();
    let elapsed = signalled.elapsed();
    println!("exited {status} after {elapsed:?}");
    assert!(status.success(), "exit status {status}");
    assert!(elapsed < Duration::from_secs(2), "exited after {elapsed:?}");
}

#[test]
fn readiness_drops_while_draining_and_the_timeout_is_enforced() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut process = Process::start(&["--drain-timeout", "2s"]);
    let started = runtime.block_on(async {
        assert_eq!(
            http_get(process.http_addr, "/healthz").await,
            (200, "ok\n".into())
        );
        assert_eq!(
            http_get(process.http_addr, "/readyz").await,
            (200, "ready\n".into())
        );
        let (status, body) = http_get(process.http_addr, "/metrics").await;
        assert_eq!(status, 200);
        assert_eq!(metric(&body, "perfcache_draining"), 0);
        assert!(body.contains("# TYPE perfcache_evictions_total counter"));
        assert_eq!(http_get(process.http_addr, "/nope").await.0, 404);

        // A client that never reads its replies keeps its connection from draining.
        let mut stalled = Raw::ready(process.addr, false).await;
        let mut stream = Vec::new();
        encode(
            2,
            &Frame::Set {
                key: b"big".to_vec(),
                value: vec![0; 60_000],
                ttl_ms: 0,
            },
            &mut stream,
        )
        .unwrap();
        for id in 3..3_000 {
            encode(
                id,
                &Frame::Get {
                    key: b"big".to_vec(),
                },
                &mut stream,
            )
            .unwrap();
        }
        stalled.send_bytes(&stream).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let started = Instant::now();
        process.signal("TERM");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            http_get(process.http_addr, "/readyz").await,
            (503, "draining\n".into())
        );
        assert_eq!(http_get(process.http_addr, "/healthz").await.0, 200);
        let (_, body) = http_get(process.http_addr, "/metrics").await;
        assert_eq!(metric(&body, "perfcache_draining"), 1);
        (started, stalled)
    });
    let (started, _stalled) = started;
    let status = process.child.wait().unwrap();
    let elapsed = started.elapsed();
    assert!(status.success(), "exit status {status}");
    assert!(
        elapsed >= Duration::from_secs(2) && elapsed < Duration::from_secs(4),
        "exited after {elapsed:?}"
    );
    process.expect_log("drain timeout passed");
}

#[test]
fn invalid_configuration_exits_with_the_setting_name() {
    let run = |args: &[&str], env: &[(&str, &str)]| {
        Command::new(BIN)
            .arg("server")
            .args(args)
            .envs(env.iter().copied())
            .output()
            .unwrap()
    };
    let output = run(&["--memory-limit", "lots"], &[]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("invalid setting memory-limit"), "{stderr}");
    let output = run(&[], &[("PERFCACHE_SHARDS", "3")]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid setting shards"));
    let output = run(&["--help"], &[]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.starts_with("Usage: perfcache server"), "{help}");
    for setting in [
        "--listen",
        "--http-listen",
        "--memory-limit",
        "--max-value-size",
        "--max-frame",
        "--drain-timeout",
        "--invalidation-queue",
        "--shards",
        "PERFCACHE_MEMORY_LIMIT",
    ] {
        assert!(help.contains(setting), "{setting} missing from {help}");
    }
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

#[test]
fn a_client_that_never_reads_cannot_grow_the_server() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&["--memory-limit", "128Mi"]);
    runtime.block_on(async {
        let mut setter = Raw::ready(process.addr, false).await;
        let written = setter
            .call(2, &set(b"big", &vec![b'v'; 512 << 10], 0))
            .await;
        assert_eq!(reply(written).status, Status::Ok);
    });
    let before = process.resident_bytes();
    let reads = (0..1_100).map(|_| Frame::Get {
        key: b"big".to_vec(),
    });
    let requests = hello_and(false, reads);
    let stalled: Vec<TcpStream> = (0..3)
        .map(|_| {
            let mut stream = TcpStream::connect(process.addr).unwrap();
            stream.write_all(&requests).unwrap();
            stream
        })
        .collect();
    std::thread::sleep(Duration::from_secs(2));
    let resident = process.resident_bytes();
    println!(
        "resident {} MiB before, {} MiB with 3 stalled readers",
        before / MIB,
        resident / MIB
    );
    assert!(resident < 400 * MIB, "resident {} MiB", resident / MIB);
    runtime.block_on(async {
        let mut other = Raw::ready(process.addr, false).await;
        assert_eq!(reply(other.call(2, &Frame::Ping).await).status, Status::Ok);
    });
    drop(stalled);
}

#[test]
fn a_subscriber_that_never_reads_gets_a_reset_instead_of_growing() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&[
        "--memory-limit",
        "64Mi",
        "--shards",
        "16",
        "--max-value-size",
        "64Ki",
    ]);
    let mut subscriber = TcpStream::connect(process.addr).unwrap();
    subscriber.write_all(&hello_and(true, [])).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    runtime.block_on(async {
        let mut writer = Raw::ready(process.addr, false).await;
        let frames = (0..3_000u32).map(|i| {
            let mut key = format!("{i:06}-").into_bytes();
            key.resize(60_000, b'k');
            set(&key, b"x", 0)
        });
        let mut stream = Vec::new();
        for (id, frame) in (2..).zip(frames) {
            encode(id, &frame, &mut stream).unwrap();
        }
        writer.send_bytes(&stream).await;
        for _ in 0..3_000 {
            assert!(writer.recv().await.is_some(), "every write is answered");
        }
    });
    std::thread::sleep(Duration::from_secs(1));
    let resident = process.resident_bytes();
    println!("resident {} MiB with a stalled subscriber", resident / MIB);
    assert!(resident < 150 * MIB, "resident {} MiB", resident / MIB);
    let (_, body) = runtime.block_on(http_get(process.http_addr, "/metrics"));
    assert!(metric(&body, "perfcache_resets_sent_total") >= 1);
    drop(subscriber);
}

#[test]
fn connections_beyond_the_limit_are_refused() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&["--max-connections", "4"]);
    runtime.block_on(async {
        let mut open = Vec::new();
        for _ in 0..4 {
            open.push(Raw::ready(process.addr, false).await);
        }
        let mut extra = Raw::connect(process.addr).await;
        let refused = extra.recv().await.expect("an error frame");
        assert!(
            matches!(
                refused.frame,
                Frame::Error {
                    code: ErrorCode::TOO_MANY_CONNECTIONS,
                    ..
                }
            ),
            "{refused:?}"
        );
        assert!(
            extra.recv().await.is_none(),
            "the extra connection is closed"
        );
        for (id, client) in (2..).zip(open.iter_mut()) {
            assert_eq!(
                reply(client.call(id, &Frame::Ping).await).status,
                Status::Ok
            );
        }
        let (_, body) = http_get(process.http_addr, "/metrics").await;
        assert_eq!(metric(&body, "perfcache_connections_refused_total"), 1);
        drop(open);
        let started = Instant::now();
        while metric(
            &http_get(process.http_addr, "/metrics").await.1,
            "perfcache_connections",
        ) > 0
        {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "connections never closed"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut later = Raw::ready(process.addr, false).await;
        assert_eq!(reply(later.call(2, &Frame::Ping).await).status, Status::Ok);
    });
}

#[test]
fn the_file_descriptor_limit_does_not_spin_the_server() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start_with_file_limit(40, &[]);
    let clients: Vec<TcpStream> = (0..64)
        .filter_map(|_| TcpStream::connect_timeout(&process.addr, Duration::from_secs(1)).ok())
        .collect();
    std::thread::sleep(Duration::from_millis(200));
    process.drain_log();
    let cpu = process.cpu_time();
    std::thread::sleep(Duration::from_secs(3));
    let used = process.cpu_time().saturating_sub(cpu);
    let errors = process
        .drain_log()
        .iter()
        .filter(|line| line.contains("accept failed"))
        .count();
    println!(
        "{} clients, {used:?} of CPU and {errors} accept errors logged in 3 s",
        clients.len()
    );
    assert!(used < Duration::from_millis(500), "{used:?} of CPU in 3 s");
    assert!(errors < 20, "{errors} accept errors logged in 3 s");
    drop(clients);
    std::thread::sleep(Duration::from_millis(1_500));
    runtime.block_on(async {
        let mut later = Raw::ready(process.addr, false).await;
        assert_eq!(reply(later.call(2, &Frame::Ping).await).status, Status::Ok);
    });
}

#[test]
fn stalled_connections_stay_within_the_documented_bound() {
    // At the default limits: max-frame 8 MiB, one value of 1 MiB, a reply budget
    // of 1 MiB + 64 KiB, 2 MiB of invalidations and 256 KiB of small buffers.
    const BOUND: u64 = 8 * MIB + MIB + MIB + 64 * 1024 + 2 * MIB + 256 * 1024;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&[]);
    runtime.block_on(async {
        let mut setter = Raw::ready(process.addr, false).await;
        let written = setter.call(2, &set(b"big", &vec![b'v'; 1 << 20], 0)).await;
        assert_eq!(reply(written).status, Status::Ok);
    });
    let before = process.resident_bytes();
    // A refused write as large as a frame can be (its length field holds exactly
    // 8 MiB), then reads that fill the reply budget.
    let mut frames = vec![set(b"refused", &vec![b'x'; 8_388_585], 0)];
    frames.extend((0..4).map(|_| Frame::Get {
        key: b"big".to_vec(),
    }));
    let requests = hello_and(false, frames);
    let stalled: Vec<TcpStream> = (0..8)
        .map(|_| {
            let mut stream = TcpStream::connect(process.addr).unwrap();
            stream.write_all(&requests).unwrap();
            stream
        })
        .collect();
    std::thread::sleep(Duration::from_secs(2));
    // The peak counts copies that lived only while a request was handled.
    let per_connection = process.peak_resident_bytes().saturating_sub(before) / 8;
    println!(
        "{} KiB per stalled connection at the peak, bound {} KiB",
        per_connection / 1024,
        BOUND / 1024
    );
    assert!(
        per_connection < BOUND,
        "{per_connection} bytes per connection"
    );
    drop(stalled);
}

#[test]
fn server_only_and_early_frames_are_refused_from_their_header() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&[]);
    runtime.block_on(async {
        // A REPLY is a server's frame; 0x81 is its opcode.
        let mut late = Raw::ready(process.addr, false).await;
        late.send_bytes(&header_of_8_mib_frame(0x81)).await;
        let error = answer_within_a_second(&mut late)
            .await
            .expect("an error frame");
        assert!(
            matches!(
                error.frame,
                Frame::Error {
                    code: ErrorCode::BAD_REQUEST,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(late.recv().await.is_none(), "the connection is closed");
        // A SET before HELLO; 0x03 is its opcode.
        let mut early = Raw::connect(process.addr).await;
        early.send_bytes(&header_of_8_mib_frame(0x03)).await;
        let error = answer_within_a_second(&mut early)
            .await
            .expect("an error frame");
        assert!(
            matches!(
                error.frame,
                Frame::Error {
                    code: ErrorCode::HANDSHAKE_REQUIRED,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(early.recv().await.is_none(), "the connection is closed");
        // An unknown opcode before HELLO is refused the same way.
        let mut unknown = Raw::connect(process.addr).await;
        unknown.send_bytes(&header_of_8_mib_frame(0x7e)).await;
        let error = answer_within_a_second(&mut unknown)
            .await
            .expect("an error frame");
        assert!(
            matches!(
                error.frame,
                Frame::Error {
                    code: ErrorCode::HANDSHAKE_REQUIRED,
                    ..
                }
            ),
            "{error:?}"
        );
        assert!(unknown.recv().await.is_none(), "the connection is closed");
        let mut other = Raw::ready(process.addr, false).await;
        assert_eq!(reply(other.call(2, &Frame::Ping).await).status, Status::Ok);
    });
}

#[test]
fn large_replies_after_small_ones_are_not_held_twice() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&[
        "--max-frame",
        "64Mi",
        "--max-value-size",
        "32Mi",
        "--shards",
        "1",
        "--memory-limit",
        "128Mi",
    ]);
    runtime.block_on(async {
        let mut setter = Raw::ready(process.addr, false).await;
        let written = setter.call(2, &set(b"big", &vec![b'v'; 32 << 20], 0)).await;
        assert_eq!(reply(written).status, Status::Ok);
    });
    let before = process.resident_bytes();
    let read = || Frame::Get {
        key: b"big".to_vec(),
    };
    let requests = hello_and(false, [Frame::Ping, read(), read()]);
    let stalled: Vec<TcpStream> = (0..4)
        .map(|_| {
            let mut stream = TcpStream::connect(process.addr).unwrap();
            stream.write_all(&requests).unwrap();
            stream
        })
        .collect();
    std::thread::sleep(Duration::from_secs(2));
    let per_connection = process.peak_resident_bytes().saturating_sub(before) / 4;
    println!(
        "{} MiB per stalled connection at the peak",
        per_connection / MIB
    );
    assert!(
        per_connection < 48 * MIB,
        "{} MiB per connection",
        per_connection / MIB
    );
    drop(stalled);
}

#[test]
fn a_key_read_after_a_reset_is_invalidated() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let process = Process::start(&[
        "--max-frame",
        "64Mi",
        "--max-value-size",
        "32Mi",
        "--shards",
        "1",
        "--memory-limit",
        "128Mi",
        "--invalidation-queue",
        "4",
    ]);
    let mut writer = runtime.block_on(Raw::ready(process.addr, false));
    let mut write = |id: u32, key: &[u8], value: &[u8]| {
        reply(runtime.block_on(writer.call(id, &set(key, value, 0)))).version
    };
    write(2, b"big", &vec![b'v'; 16 << 20]);
    write(3, b"y", b"old");
    // The subscriber asks for a large value and does not read, so the server's
    // writer blocks while other writes overflow its invalidations.
    let mut subscriber = TcpStream::connect(process.addr).unwrap();
    let big = || Frame::Get {
        key: b"big".to_vec(),
    };
    subscriber.write_all(&hello_and(true, [big()])).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    for i in 0..10u32 {
        write(10 + i, format!("k{i}").as_bytes(), b"v");
    }
    std::thread::sleep(Duration::from_millis(200));
    let mut request = Vec::new();
    encode(3, &big(), &mut request).unwrap();
    subscriber.write_all(&request).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    subscriber
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut frames = Frames {
        stream: subscriber.try_clone().unwrap(),
        buffer: Vec::new(),
    };
    let mut replies = Vec::new();
    loop {
        let decoded = frames.next();
        match decoded.frame {
            Frame::Reset => break,
            Frame::Reply(_) => replies.push(decoded.request_id),
            Frame::Welcome(_) | Frame::Invalidate { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(replies, [2, 3], "the reset follows both large replies");
    request.clear();
    encode(4, &Frame::Get { key: b"y".to_vec() }, &mut request).unwrap();
    subscriber.write_all(&request).unwrap();
    loop {
        let decoded = frames.next();
        if decoded.request_id == 4 {
            assert_eq!(reply(decoded.frame).value, b"old");
            break;
        }
    }
    let version = write(30, b"y", b"new");
    subscriber
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    loop {
        if let Frame::Invalidate { entries } = frames.next().frame
            && entries.iter().any(|(key, v)| key == b"y" && *v == version)
        {
            break;
        }
    }
}

#[test]
fn json_log_lines_parse() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut process = Process::start(&["--log-format", "json"]);
    runtime.block_on(async {
        let mut bad = Raw::ready(process.addr, false).await;
        bad.send_bytes(&[6, 0, 0, 0, 0x7E, 0, 1, 0, 0, 0]).await;
        while bad.recv().await.is_some() {}
    });
    process.signal("TERM");
    assert!(process.child.wait().unwrap().success());
    let mut lines = vec![process.first_line.clone()];
    // The channel closes once the reader thread has forwarded every line.
    lines.extend(process.log.iter());
    let mut messages = Vec::new();
    for line in &lines {
        let record: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
        let time = record["time"]
            .as_str()
            .unwrap_or_else(|| panic!("no time: {line}"));
        let bytes = time.as_bytes();
        assert!(
            time.len() == 24
                && time.ends_with('Z')
                && bytes[4] == b'-'
                && bytes[10] == b'T'
                && bytes[19] == b'.',
            "not an RFC 3339 UTC time: {time}"
        );
        assert!(
            ["info", "warn", "debug"].contains(&record["level"].as_str().unwrap_or("")),
            "{line}"
        );
        messages.push(record["message"].as_str().unwrap().to_owned());
    }
    for expected in [
        "listening on",
        "closing after bad frame",
        "draining",
        "all connections drained",
    ] {
        assert!(
            messages.iter().any(|m| m.contains(expected)),
            "no {expected:?} in {messages:?}"
        );
    }
}

#[test]
fn unknown_log_format_exits_2() {
    let output = Command::new(BIN)
        .args(["server", "--log-format", "yaml"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("invalid setting log-format"), "{stderr}");
    assert!(stderr.contains("text or json"), "{stderr}");
}

#[test]
fn startup_errors_follow_the_log_format() {
    for (args, env) in [
        (&["server", "--shards", "3"][..], Some("json")),
        (&["server", "--log-format=json", "--shards", "3"][..], None),
    ] {
        let mut command = Command::new(BIN);
        command.args(args).env_remove("PERFCACHE_LOG_FORMAT");
        if let Some(format) = env {
            command.env("PERFCACHE_LOG_FORMAT", format);
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let record: serde_json::Value =
            serde_json::from_str(stderr.trim()).unwrap_or_else(|e| panic!("{e}: {stderr}"));
        assert_eq!(record["level"], "error", "{stderr}");
        assert!(
            record["message"]
                .as_str()
                .unwrap()
                .contains("invalid setting shards"),
            "{stderr}"
        );
    }
}
