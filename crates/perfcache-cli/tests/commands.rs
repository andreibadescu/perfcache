//! Scenarios for the key, connection, metrics and usage commands against a running server.

#[path = "../../perfcache-server/tests/common/mod.rs"]
mod common;
mod support;

use std::net::TcpListener;
use std::time::{Duration, Instant};

use common::config;
use support::{Running, closed_port, perfcache, text};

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
}

#[test]
fn server_error_exits_3() {
    let running = Running::start(config());
    let too_large = vec![b'x'; 100 * 1024];
    let output = perfcache(
        &["set", "big", "--server", &running.addr()],
        &[],
        &too_large,
    );
    let (stdout, stderr) = text(&output);
    assert_eq!(output.status.code(), Some(3), "{stdout} {stderr}");
    assert!(stderr.contains("exceeds the maximum of 65536"), "{stderr}");
    assert_eq!(stdout, "");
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
    let cases: [(&[&str], &str); 9] = [
        (&[], "subcommand"),
        (&["frob"], "frob"),
        (&["get"], "KEY"),
        (&["get", "a", "b"], "b"),
        (&["get", "k", "--bogus", "1"], "--bogus"),
        (&["get", "k", "--server"], "--server"),
        (&["set", "k", "v", "--ttl", "soon"], "ttl"),
        (&["get", "k", "--timeout", "0ms"], "timeout"),
        (&["bench", "--connections", "0"], "connections"),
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
