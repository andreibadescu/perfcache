# Tasks: finish hardening the server

## 1. Tests first

- [ ] 1.1 Write failing tests for header refusal and reset ordering, and tests for the flags and large-reply fixes

## 2. Server

- [ ] 2.1 Refuse early and server-only frames from their header, and drop decoded frames before awaiting errors
- [ ] 2.2 Write resets and invalidations after the batch's replies

## 3. Verification

- [ ] 3.1 Run `./check`, verify each scenario, correct the `harden` evidence for the reverted boundary check, and record the evidence

## Evidence
