//! Scenarios that need the server as a process: shutdown, configuration and health.

mod common;

use std::process::Command;
use std::time::{Duration, Instant};

use common::{Process, Raw, http_get, metric};
use perfcache_core::protocol::{Frame, Status, encode};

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
        std::net::TcpStream::connect(addr).is_err(),
        "new connections are refused"
    );
    assert!(std::net::TcpStream::connect(http_addr).is_err());
    process.expect_log("all connections drained");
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
        Command::new(env!("CARGO_BIN_EXE_perfcache-server"))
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
    assert!(String::from_utf8_lossy(&output.stdout).contains("PERFCACHE_MEMORY_LIMIT"));
}
