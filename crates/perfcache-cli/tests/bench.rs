//! Scenarios for `perfcache bench`, the quick load test.

#[path = "../../perfcache-server/tests/common/mod.rs"]
mod common;
mod support;

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::config;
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
