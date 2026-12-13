# Tasks: answer requests still in transit when draining

## 1. Server

- [x] 1.1 Add a process test that sends the second half of a batch after the drain starts, and confirm it fails against the current server
- [x] 1.2 Read each connection until 250 ms pass without new bytes or the client closes, while draining
- [x] 1.3 Check that idle connections close within 1 s and the process exits within 2 s

## 2. Documentation

- [x] 2.1 Say in the README what a drain waits for

## Evidence

- PASS | Requests arriving during the drain are answered | cargo test -p perfcache-server --test process requests_arriving_during_the_drain_are_answered: 2,500 requests answered, SIGTERM, /readyz turns 503, 50 ms more, then the other 2,500 sent; first against the old server 5 times, then 30 rounds of it and sigterm_drains_in_flight_requests with the fix | old server: 2,500 of 5,000 answered in 4 runs, and in the fifth it had already exited before /readyz could be polled; with the fix all 5,000 answered with status Ok and exit 0 in 30 of 30 rounds, and the original drain test, which failed 1 in 30 runs before, passed 30 of 30
- PASS | Idle connections close after the quiet period | same test with an idle second connection, run with --nocapture | the idle connection closed within the asserted 1 s and the process exited 0 after 266 ms and 315 ms in the two drain tests, against a 2 s assertion and a 5 s drain timeout; ./check passes with 109 tests and OpenSpec validating 7 changes
