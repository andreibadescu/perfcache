//! Scenarios for `perfcache bench`, the quick load test.

#[path = "../../perfcache-server/tests/common/mod.rs"]
mod common;
mod support;

use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::config;
use perfcache_core::protocol::{
    DEFAULT_MAX_FRAME, ErrorCode, Frame, PROTOCOL_VERSION, Reply, Status, Welcome, decode, encode,
};
use support::{BIN, Process, Running, perfcache, text};

/// The first number after `label` on the line that starts with it.
fn field(stdout: &str, label: &str) -> String {
    let line = stdout
        .lines()
        .find(|line| line.starts_with(label))
        .unwrap_or_else(|| panic!("no {label} line in {stdout}"));
    line[label.len()..].trim().to_owned()
}

#[test]
fn bench_reports_throughput_and_latency() {
    let running = Running::start(config());
    let before = running.requests();
    let output = perfcache(
        &[
            "bench",
            "--server",
            &running.addr(),
            "--connections",
            "2",
            "--duration",
            "1s",
        ],
        &[],
        b"",
    );
    let (stdout, stderr) = text(&output);
    println!("{stdout}");
    assert_eq!(output.status.code(), Some(0), "{stdout} {stderr}");
    let requests = field(&stdout, "requests");
    let count: u64 = requests
        .split_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("no request count in {requests:?}"));
    assert!(count > 0);
    assert!(
        requests.contains("/s") && requests.ends_with(", 0 failed"),
        "{requests}"
    );
    assert_eq!(field(&stdout, "read hits"), "100.00%");
    let latency = field(&stdout, "latency");
    for label in ["p50 ", "p99 ", "p999 ", "max "] {
        assert!(latency.contains(label), "{label} missing from {latency}");
    }
    let served = running.requests() - before;
    assert!(
        served >= count,
        "the server served {served} of {count} requests"
    );
}

#[test]
fn bench_fails_when_the_server_goes_away() {
    let mut process = Process::start(&[]);
    let bench = Command::new(BIN)
        .args(["bench", "--duration", "20s", "--server"])
        .arg(process.addr.to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(700));
    let killed = Instant::now();
    process.child.kill().unwrap();
    let output = bench.wait_with_output().unwrap();
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(3), "{stdout} {stderr}");
    assert!(stderr.contains("connection"), "{stderr}");
    assert!(
        killed.elapsed() < Duration::from_secs(5),
        "stopped after {:?}",
        killed.elapsed()
    );
}

/// Serves one connection: welcomes it, accepts writes and refuses every read.
fn refuse_reads(listener: &TcpListener) {
    let (mut stream, _) = listener.accept().expect("bench connects");
    let mut buffer = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let mut out = Vec::new();
        while let Some(decoded) =
            decode(&buffer, DEFAULT_MAX_FRAME).expect("bench sends valid frames")
        {
            buffer.drain(..decoded.len);
            let answer = match decoded.frame {
                Frame::Hello { .. } => Frame::Welcome(Welcome {
                    versions: vec![PROTOCOL_VERSION],
                    max_frame: DEFAULT_MAX_FRAME,
                    max_value: 1 << 20,
                    run_id: 1,
                }),
                Frame::Get { .. } => Frame::Error {
                    code: ErrorCode::BAD_REQUEST,
                    message: "refused on purpose".to_owned(),
                },
                _ => Frame::Reply(Reply {
                    status: Status::Ok,
                    version: 1,
                    ttl_ms: 0,
                    value: Vec::new(),
                }),
            };
            encode(decoded.request_id, &answer, &mut out).expect("a valid answer");
        }
        if stream.write_all(&out).is_err() {
            return;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
        }
    }
}

#[test]
fn refused_requests_fail_the_bench() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = listener.local_addr().unwrap().to_string();
    let fake = std::thread::spawn(move || refuse_reads(&listener));
    let args = [
        "bench",
        "--server",
        &server,
        "--connections",
        "1",
        "--keys",
        "10",
        "--reads",
        "100",
        "--duration",
        "200ms",
    ];
    let output = perfcache(&args, &[], b"");
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(3), "{stdout} {stderr}");
    let requests = field(&stdout, "requests");
    let count = requests.split_whitespace().next().unwrap();
    assert!(
        count != "0" && requests.ends_with(&format!(", {count} failed")),
        "every read fails: {requests}"
    );
    assert!(
        stderr.contains(&format!("{count} requests failed")),
        "{stderr}"
    );
    fake.join().unwrap();
}
