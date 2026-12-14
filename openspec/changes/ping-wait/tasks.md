# Tasks: ping until the server answers

## 1. Ping

- [x] 1.1 Write failing tests for the three scenarios, then add `--wait` to ping

## 2. Docs, kind test and version

- [x] 2.1 Use `ping --wait` in the docs and `scripts/kind-test`, set the version to 0.1.1 in Cargo.toml, Cargo.lock and the chart, and regenerate the manifest
- [x] 2.2 Run `./check` and the kind test in the lab, and record the evidence
- [x] R1 Refuse a `--wait` or bench `--duration` too long to count a deadline from, wait as long for the refused client in the kind test as for the admitted ones, and say that the last attempt can overrun the wait

## Evidence

- PASS | Ping waits for a server that starts late | test ping_waits_for_a_server_that_starts_late at cb65625: ping --wait 10s spawned against a free port, the server started on it 500 ms later | exit 0 and "reply from 127.0.0.1:PORT in N ms"; before the change it failed (exit 2, --wait unknown); in the lab at cb65625 scripts/kind-test's first command in each namespace and the check of the replacement pod used ping --wait 60s and passed, where v0.1.0's plain ping right after helm install --wait had been refused (reproduced on kind: the first client exited 3 with "Connection refused", later ones answered)
- PASS | Ping gives up after the wait | test ping_gives_up_after_the_wait at cb65625 | exit 3 after 600 ms to 1.5 s with the address and "Connection refused" on stderr; a first version that stopped retrying one interval before the deadline gave up after 525 ms and failed this test, so the last attempt now happens at the deadline
- PASS | An invalid wait is a usage error | case ["ping", "--wait", "soon"] in invalid_usage_exits_2 at cb65625 | exit 2 naming wait, and the listener accepted nothing; ./check exit 0 with 165 tests in 19 suites; scripts/release-version v0.1.1 matches Cargo.toml, Cargo.lock and the chart; the cli.md example run as written printed 1, hello, the round trip and perfcache_connections_total 4. While running ./check, store::tests::keys_read_before_they_are_written_win_admission failed 2 of 40 runs because the random hash seed can make its small sketch collide; d2098a7 gives that test a fixed seed (20 of 20 pass)
- PASS | R1 | final review at 6342abf passed with no blockers and found F1 (ping --wait 9999999999999999999s panicked with an Instant overflow, exit 101; bench --duration had the same flaw), F2 (the kind test gave the refused client 10 s while admitted clients now wait 60 s) and R-B (the last attempt can overrun the wait); fixed at 7dacf81, before tagging | both values now exit 2 with "invalid --wait ... is too long" and "invalid --duration ... is too long", covered by two new invalid_usage_exits_2 cases; the refused client in the kind test waits 60 s like the admitted ones and still timed out, and the kind test passed in the lab at 7dacf81; cli.md says the last attempt can overrun the wait by its own --timeout; the scenario's limit of 1.5 s, loosened from "well before a second" before the tests ran, leaves room for process start-up on a loaded machine (the reviewer measured 609 ms); ./check exit 0 with 165 tests in 19 suites
