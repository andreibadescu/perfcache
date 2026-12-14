//! Scenarios for the key, connection, metrics and usage commands against a running server.

#[path = "../../perfcache-server/tests/common/mod.rs"]
mod common;
mod support;

use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use common::config;
use perfcache_server::Config;
use support::{BIN, Running, closed_port, perfcache, text};

#[test]
fn set_get_and_delete_a_key() {
    let running = Running::start(config());
    let server = running.addr();
    let value = b"\x00\xffbinary\nvalue";
    let output = perfcache(&["set", "user:1", "--server", &server], &[], value);
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    let version: u64 = stdout.trim().parse().expect("set prints the version");
    assert!(version > 0);

    let output = perfcache(&["get", "--server", &server, "user:1"], &[], b"");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    assert_eq!(output.stdout, value, "get prints exactly the written bytes");

    let output = perfcache(&["del", "user:1", "--server", &server], &[], b"");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    assert_eq!(output.stdout, b"");

    let output = perfcache(&["get", "user:1", "--server", &server], &[], b"");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");

    let output = perfcache(&["set", "--server", &server, "--", "-dash", "v"], &[], b"");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    let output = perfcache(&["get", "--server", &server, "--", "-dash"], &[], b"");
    assert_eq!(output.stdout, b"v", "-- lets a key start with a dash");
}

#[test]
fn a_key_set_with_a_ttl_expires() {
    let running = Running::start(config());
    let server = running.addr();
    let output = perfcache(
        &[
            "set", "session", "token", "--ttl", "200ms", "--server", &server,
        ],
        &[],
        b"",
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    let output = perfcache(&["get", "session", "--server", &server], &[], b"");
    assert_eq!(output.stdout, b"token");
    std::thread::sleep(Duration::from_millis(400));
    let output = perfcache(&["get", "session", "--server", &server], &[], b"");
    assert_eq!(output.status.code(), Some(1), "{}", text(&output).1);
    assert_eq!(output.stdout, b"");
}

#[test]
fn missing_key_exits_1() {
    let running = Running::start(config());
    let server = running.addr();
    for command in ["get", "del"] {
        let output = perfcache(&[command, "nothing", "--server", &server], &[], b"");
        assert_eq!(
            output.status.code(),
            Some(1),
            "{command}: {}",
            text(&output).1
        );
        assert_eq!(output.stdout, b"", "{command}");
    }
}

#[test]
fn address_comes_from_the_environment_and_the_flag_wins() {
    let running = Running::start(config());
    let server = running.addr();
    let output = perfcache(
        &["set", "k", "from-env"],
        &[("PERFCACHE_SERVER", &server)],
        b"",
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    let closed = closed_port().to_string();
    let output = perfcache(
        &["get", "k", "--server", &server],
        &[("PERFCACHE_SERVER", &closed)],
        b"",
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    assert_eq!(output.stdout, b"from-env");
}

#[test]
fn unreachable_server_exits_3() {
    let closed = closed_port().to_string();
    let commands: [&[&str]; 6] = [
        &["get", "k"],
        &["set", "k", "v"],
        &["del", "k"],
        &["ping"],
        &["stats", "--http", &closed],
        &["bench", "--duration", "1s"],
    ];
    for args in commands {
        let started = Instant::now();
        let output = perfcache(
            &[args, &["--server", &closed, "--timeout", "500ms"]].concat(),
            &[],
            b"",
        );
        let (stdout, stderr) = text(&output);
        assert_eq!(output.status.code(), Some(3), "{args:?}: {stdout} {stderr}");
        assert!(
            stderr.contains(&closed),
            "{args:?} names the address: {stderr}"
        );
        assert!(started.elapsed() < Duration::from_secs(5), "{args:?}");
    }

    // A server that accepts connections but never answers.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = silent.local_addr().unwrap().to_string();
    for args in [&["get", "k"][..], &["bench", "--duration", "1s"]] {
        let started = Instant::now();
        let output = perfcache(
            &[args, &["--server", &addr, "--timeout", "300ms"]].concat(),
            &[],
            b"",
        );
        let elapsed = started.elapsed();
        let (stdout, stderr) = text(&output);
        assert_eq!(output.status.code(), Some(3), "{args:?}: {stdout} {stderr}");
        assert!(
            stderr.contains(&format!("no answer from {addr} within the timeout")),
            "{args:?}: {stderr}"
        );
        assert!(
            elapsed >= Duration::from_millis(300) && elapsed < Duration::from_secs(2),
            "{args:?} gave up after {elapsed:?}"
        );
    }
}

#[test]
fn server_error_exits_3() {
    let running = Running::start(config());
    // Above the value limit, and above the 8 MiB frame limit too.
    for size in [100 * 1024, 8_400_000] {
        let too_large = vec![b'x'; size];
        let output = perfcache(
            &["set", "big", "--server", &running.addr()],
            &[],
            &too_large,
        );
        let (stdout, stderr) = text(&output);
        assert_eq!(output.status.code(), Some(3), "{size}: {stdout} {stderr}");
        assert!(
            stderr.contains(&format!(
                "value of {size} bytes exceeds the maximum of 65536"
            )),
            "{size}: {stderr}"
        );
        assert_eq!(stdout, "");
    }
}

#[test]
fn values_up_to_the_servers_frame_limit_round_trip() {
    let running = Running::start(Config {
        memory_limit: 1 << 30,
        max_frame: 64 << 20,
        max_value_size: 32 << 20,
        ..config()
    });
    let server = running.addr();
    let value: Vec<u8> = (0..10_000_000u32).map(|i| (i % 251) as u8).collect();
    let output = perfcache(&["set", "big", "--server", &server], &[], &value);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    let output = perfcache(&["get", "big", "--server", &server], &[], b"");
    assert_eq!(output.status.code(), Some(0), "{}", text(&output).1);
    assert!(output.stdout == value, "get returns the 10 MB value");
}

#[test]
fn ping_reports_the_round_trip() {
    let running = Running::start(config());
    let server = running.addr();
    let output = perfcache(&["ping", "--server", &server], &[], b"");
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stdout.contains(&server) && stdout.contains(" ms"),
        "{stdout}"
    );
}

#[test]
fn ping_waits_for_a_server_that_starts_late() {
    let addr = closed_port();
    let server = addr.to_string();
    let ping = Command::new(BIN)
        .args(["ping", "--server", &server, "--wait", "10s"])
        .env_remove("PERFCACHE_SERVER")
        .env_remove("PERFCACHE_TIMEOUT")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start perfcache ping");
    std::thread::sleep(Duration::from_millis(500));
    let running = Running::start(Config {
        listen: addr,
        ..config()
    });
    let output = ping.wait_with_output().expect("ping finishes");
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stdout.contains(&server) && stdout.contains(" ms"),
        "{stdout}"
    );
    drop(running);
}

#[test]
fn ping_gives_up_after_the_wait() {
    let closed = closed_port().to_string();
    let started = Instant::now();
    let output = perfcache(&["ping", "--server", &closed, "--wait", "600ms"], &[], b"");
    let elapsed = started.elapsed();
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(3), "{stdout} {stderr}");
    assert!(
        stderr.contains(&closed) && stderr.contains("refused"),
        "names the address and the last error: {stderr}"
    );
    assert!(
        elapsed >= Duration::from_millis(600) && elapsed < Duration::from_millis(1500),
        "gave up after {elapsed:?}"
    );
}

#[test]
fn stats_prints_the_servers_metrics() {
    let running = Running::start(config());
    let server = running.addr();
    perfcache(&["set", "k", "v", "--server", &server], &[], b"");
    perfcache(&["get", "k", "--server", &server], &[], b"");
    let output = perfcache(&["stats", "--http", &running.http()], &[], b"");
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert!(
        stdout
            .lines()
            .all(|line| !line.starts_with('#') && !line.is_empty()),
        "{stdout}"
    );
    for line in [
        "perfcache_requests_total{op=\"get\"} 1",
        "perfcache_requests_total{op=\"set\"} 1",
    ] {
        assert!(
            stdout.lines().any(|l| l == line),
            "{line} missing from {stdout}"
        );
    }
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("perfcache_memory_bytes ")),
        "{stdout}"
    );
}

#[test]
fn help_lists_every_subcommand() {
    let output = perfcache(&["--help"], &[], b"");
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    for command in ["server", "get", "set", "del", "ping", "stats", "bench"] {
        assert!(
            stdout.lines().any(|l| l.trim_start().starts_with(command)),
            "{command} missing from {stdout}"
        );
    }
    let output = perfcache(&["get", "--help"], &[], b"");
    let (stdout, _) = text(&output);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout.starts_with("Usage: perfcache get"), "{stdout}");
    for option in ["--server", "PERFCACHE_SERVER", "--timeout"] {
        assert!(stdout.contains(option), "{option} missing from {stdout}");
    }
}

#[test]
fn invalid_usage_exits_2() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let server = listener.local_addr().unwrap().to_string();
    let cases: [(&[&str], &str); 12] = [
        (&[], "subcommand"),
        (&["frob"], "frob"),
        (&["get"], "KEY"),
        (&["get", "a", "b"], "b"),
        (&["get", "k", "--bogus", "1"], "--bogus"),
        (&["get", "k", "--server"], "--server"),
        (&["set", "k", "v", "--ttl", "soon"], "ttl"),
        (&["get", "k", "--timeout", "0ms"], "timeout"),
        (&["bench", "--connections", "0"], "connections"),
        (&["ping", "--wait", "soon"], "wait"),
        (&["ping", "--wait", "9999999999999999999s"], "wait"),
        (&["bench", "--duration", "9999999999999999999s"], "duration"),
    ];
    for (args, problem) in cases {
        let output = perfcache(&[args, &["--server", &server][..]].concat(), &[], b"");
        let (stdout, stderr) = text(&output);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {stdout} {stderr}");
        assert!(
            stderr.contains(problem),
            "{args:?} should name {problem}: {stderr}"
        );
    }
    let output = perfcache(&["get", "k", "--server", "not-an-address"], &[], b"");
    assert_eq!(output.status.code(), Some(2), "{}", text(&output).1);
    assert!(
        listener.accept().is_err(),
        "misuse sends nothing to the server"
    );
}

#[test]
fn every_metric_is_documented() {
    let page = include_str!("../../../docs/src/observability.md");
    let running = Running::start(config());
    let (_, body) = running
        .runtime
        .block_on(common::http_get(running.server.http_addr(), "/metrics"));
    // Each metric's table row names it with the type the server declares.
    let types: Vec<(&str, &str)> = body
        .lines()
        .filter_map(|line| line.strip_prefix("# TYPE "))
        .filter_map(|rest| rest.split_once(' '))
        .collect();
    let names: std::collections::BTreeSet<&str> = body
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split(['{', ' ']).next().unwrap())
        .collect();
    assert!(
        names.len() > 10 && names.len() == types.len(),
        "{names:?} {types:?}"
    );
    for (name, kind) in types {
        let row = format!("| `{name}` | {kind} |");
        assert!(
            page.contains(&row),
            "no row {row:?} on the Observability page"
        );
    }
}

#[test]
fn every_server_setting_is_on_the_tuning_page() {
    let page = include_str!("../../../docs/src/tuning.md");
    let output = perfcache(&["server", "--help"], &[], b"");
    let (help, _) = text(&output);
    let flags: Vec<&str> = help
        .split_whitespace()
        .filter(|word| word.starts_with("--") && word.len() > 2)
        .collect();
    assert!(flags.len() >= 11, "{flags:?}");
    for flag in flags {
        assert!(
            page.contains(&format!("`{flag}`")),
            "{flag} is not on the Tuning page"
        );
    }
}
