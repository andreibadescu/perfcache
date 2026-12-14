# Tasks: one `perfcache` command

## 1. Binary

- [x] 1.1 Write the CLI scenarios as failing tests in a new `crates/perfcache-cli` package and move the process-level server tests there
- [x] 1.2 Move the server's `main` into `perfcache server` and remove the `perfcache-server` binary

## 2. Commands

- [x] 2.1 Add the option parser, help and exit statuses
- [x] 2.2 Add `get`, `set`, `del` and `ping` over a blocking connection, and `stats` over HTTP
- [x] 2.3 Add `bench`

## 3. Integration

- [x] 3.1 Start perfcache through `perfcache server` in `scripts/bench` and `bench/compose.yaml`
- [x] 3.2 Document the command in the README and update references to `perfcache-server`

## 4. Verification

- [x] 4.1 Run `./check` in the development container and verify each scenario
- [x] 4.2 Run a quick perfcache benchmark and `perfcache bench` in the lab VM, and record the evidence

## 5. Repairs

- [x] R1 Read frames up to the frame limit the server announces, refuse values above its value limit before sending, test a server that never replies, wait for the server in the README example and describe the pre-fill as built

## Evidence

- PASS | Server runs as a subcommand | cargo test -p perfcache-cli --test server at f433424 (sigterm_drains_in_flight_requests, requests_arriving_during_the_drain_are_answered, readiness_drops_while_draining_and_the_timeout_is_enforced, malformed_frame_closes_only_that_connection, all launching `perfcache server`) | 5 passed; all 5 failed against a stub `main` first; in the lab at c746599 `perfcache server` served 13.2 M requests, then logged "all connections drained, exiting" on SIGTERM and exited 0
- PASS | Invalid server setting exits 2 | invalid_configuration_exits_with_the_setting_name runs `perfcache server --memory-limit lots` and `PERFCACHE_SHARDS=3 perfcache server`, then `perfcache server --help` | both exit 2 naming memory-limit and shards; help starts "Usage: perfcache server" and lists all 8 settings and PERFCACHE_MEMORY_LIMIT
- PASS | Benchmark starts the server through the CLI | scripts/lab run c746599 with BENCH_QUICK=1 BENCH_TARGETS=perfcache scripts/bench, then ls target/release | compose runs `/bench/perfcache server`; the latency, stampede and efficiency suites completed with 0 errors and lab exit 0; target/release holds perfcache and perfcache-bench, and "no perfcache-server binary" was printed
- PASS | Set, get and delete a key | set_get_and_delete_a_key writes "\x00\xffbinary\nvalue" from stdin | set exits 0 printing a version above 0, get prints exactly those bytes, del exits 0 with empty stdout, the next get exits 1 with empty stdout, and `--` lets the key "-dash" round-trip; with get's not-found branch removed this test and two others failed
- PASS | A key set with a TTL expires | a_key_set_with_a_ttl_expires sets with --ttl 200ms | get prints "token" at once and exits 1 with empty stdout after 400 ms
- PASS | Missing key exits 1 | missing_key_exits_1 runs get and del on an absent key | both exit 1 with empty stdout
- PASS | Address comes from the environment and the flag wins | address_comes_from_the_environment_and_the_flag_wins | set through PERFCACHE_SERVER exits 0; get with PERFCACHE_SERVER on a closed port and --server on the running server prints "from-env"; unit test flags_win_over_variables_and_errors_name_the_source covers --timeout over PERFCACHE_TIMEOUT
- PASS | Unreachable server exits 3 | unreachable_server_exits_3 runs get, set, del, ping, stats and bench against a closed port with --timeout 500ms, then get and bench against a listener that never answers with --timeout 300ms | each exits 3 within 5 s and names the address, for example "perfcache: cannot reach 127.0.0.1:1: Connection refused (os error 111)"; against the silent listener both exit 3 after 300 ms to 2 s with "no answer from ADDR within the timeout"
- PASS | Server error exits 3 | server_error_exits_3 at 70f1fea sets a 100 KiB value and an 8,400,000-byte value, above the 8 MiB frame limit, against a 64 KiB value limit | both exit 3 with "value of N bytes exceeds the maximum of 65536 that ADDR accepts" and empty stdout; before R1 the larger value exited 3 with "Broken pipe"
- PASS | Ping reports the round trip | ping_reports_the_round_trip, and by hand in the container | exit 0, prints "reply from 127.0.0.1:7470 in 0.085 ms"
- PASS | Stats prints the server's metrics | stats_prints_the_servers_metrics after one set and one get, and in the lab | exit 0, no comment or blank lines, `perfcache_requests_total{op="get"} 1` and `{op="set"} 1` lines and a perfcache_memory_bytes line; the lab run printed perfcache_entries 10000 after bench
- PASS | Help lists every subcommand | help_lists_every_subcommand runs `perfcache --help` and `perfcache get --help` | both exit 0; the first lists server, get, set, del, ping, stats and bench, the second starts "Usage: perfcache get" with --server, PERFCACHE_SERVER and --timeout
- PASS | Invalid usage exits 2 | invalid_usage_exits_2 tries no subcommand, frob, get without KEY, an extra argument, --bogus, --server without a value, --ttl soon, --timeout 0ms, --connections 0 and --server not-an-address, against a listener it holds | each exits 2 naming the problem, for example "perfcache: missing KEY", and the listener accepted no connection
- PASS | Bench reports throughput and latency | bench_reports_throughput_and_latency with 2 connections for 1 s, and scripts/lab run c746599 with the server on CPUs 0-1 and `perfcache bench --duration 10s` on CPUs 2-4 | test exit 0 with 0 failed, read hits 100.00%, p50, p99, p999 and max, and the server's request counter rose by at least the reported count; lab: 13,219,920 requests in 10.00 s, 1,321,978/s, 0 failed, read hits 100.00%, p50 46.7 µs, p99 81.0 µs, p999 130.9 µs, max 1623.0 µs
- PASS | Bench fails when the server goes away | bench_fails_when_the_server_goes_away kills a `perfcache server` process 700 ms into a 20 s bench | bench exits 3 within 5 s of the kill and stderr reports the connection
- PASS | Refused requests fail the bench | refused_requests_fail_the_bench against a fake server that answers every read with an error frame | exit 3, the report shows every request failed, and stderr says "N requests failed"; with the failure count removed from bench.rs the test failed
- PASS | R1 | review R1 at 4622a7b found B1 (replies over 8 MiB undecodable), B2 (Broken pipe for values above the frame limit), D1 (README example raced the server start), D2 (design described the pre-fill wrongly) and R1 (no silent-server test); fixed at 70f1fea and rerun with scripts/dev-vm run ./check | values_up_to_the_servers_frame_limit_round_trip, against a server with a 64 MiB frame and 32 MiB value limit, set and got a 10,000,000-byte value byte for byte, and failed before the fix with "frame length 10000023 exceeds the limit of 8388608"; server_error_exits_3 and unreachable_server_exits_3 pass as recorded above; the README example pasted as one block printed 1, hello, the ping and the metrics; design.md now says the first connection writes every key; ./check exit 0 with 137 tests in 20 suites
