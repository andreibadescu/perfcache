# Tasks: answer requests still in transit when draining

## 1. Server

- [ ] 1.1 Add a process test that sends the second half of a batch after the drain starts, and confirm it fails against the current server
- [ ] 1.2 Read each connection until 250 ms pass without new bytes or the client closes, while draining
- [ ] 1.3 Check that idle connections close within 1 s and the process exits within 2 s

## 2. Documentation

- [ ] 2.1 Say in the README what a drain waits for

## Evidence

- BLOCKED | Requests arriving during the drain are answered | not run | not implemented yet
- BLOCKED | Idle connections close after the quiet period | not run | not implemented yet
