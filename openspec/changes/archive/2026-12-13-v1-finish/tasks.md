# Tasks: finish v1

## 1. Scope

- [x] 1.1 Remove the `delivery` change, and make the README goal, change list and "Not in v1" describe v1 as the library, server, client and benchmarks
- [x] 1.2 Replace the owner's home path and LAN addresses in `dev-env-and-l1` evidence with labels

## 2. Fixes

- [x] 2.1 Fail a latency run with failed requests, and write a failed result when the harness exits without one
- [x] 2.2 Add the lab lock
- [x] 2.3 Verify the three scenarios

## Evidence

- PASS | Target lost during a run is reported | scripts/lab run with BENCH_TARGETS=redis BENCH_SUITES=latency BENCH_QUICK=1 scripts/bench and docker kill of the Redis container 2 s into the harness run, first at 654175b and then at 5e17e59; also killing the harness container itself at 5e17e59 | at 654175b the run exited 0 with "20000 errors" in a normal row and "Failed targets: None"; at 5e17e59 the report lists "redis (latency): error during the run: 20000 of 20000 requests failed over 2 repeats" and the run exits 1; with the harness killed, "harness exited with status 137 without a result" plus the target's last log lines, exit 1; 0 containers left each time; unit test failed_requests_fail_the_latency_run passes and ./check passes with 110 tests
- PASS | Second lab run is refused | while the first lab run at 654175b held the lock: scripts/lab run HEAD true, then scripts/lab delete | both exit 2, "Another lab run holds ~/.colima-perfcache/perfcache-lab.lock. If none is running, remove it with rmdir." and "A lab run holds ..."; the first run finished normally with exit 0 and deleted its VM
- PASS | Lock is released after a run | ls of the lock folder after the run at 654175b (exit 0) and after the runs at 5e17e59 (exit 1 twice), each next run starting normally | the lock folder was absent after every run, and each of the following runs took the lock and started
