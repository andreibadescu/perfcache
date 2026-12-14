# Documentation

## ADDED Requirements

### Requirement: Deployment facts are documented

The documentation SHALL state that perfcache has no authentication or TLS and
belongs on a private network, how to size the server's memory for its
connections, and claims that match the code.

#### Scenario: Server docs state the trust model and the memory bound

- **WHEN** a reader opens the L2 server page
- **THEN** it says the server has no authentication or TLS and must only be reachable by trusted clients, and gives the worst-case memory as a formula of the memory limit, the connection limit, the frame limit and the value limit

#### Scenario: Example output and memory claims are current

- **WHEN** the L1 example runs on 6 CPUs and the benchmark page is compared with the server page
- **THEN** the page shows the example's real output, and the benchmark page does not claim the limit covers allocator overhead
