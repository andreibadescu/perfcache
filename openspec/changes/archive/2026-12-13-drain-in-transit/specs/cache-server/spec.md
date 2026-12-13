# Cache server

## ADDED Requirements

### Requirement: Drain answers requests still in transit

While draining, the server SHALL keep reading each open connection until it has
received nothing for 250 ms or the client closes it, and SHALL answer every
complete request it receives in that time, within the drain timeout.

#### Scenario: Requests arriving during the drain are answered

- **WHEN** a client sends half of 5,000 pipelined requests, the server receives SIGTERM and starts draining, and the client then sends the other half
- **THEN** every one of the 5,000 requests gets a reply and the server exits 0

#### Scenario: Idle connections close after the quiet period

- **WHEN** the server receives SIGTERM while one connection is idle
- **THEN** that connection is closed within 1 s and the process exits within 2 s, well before the drain timeout
