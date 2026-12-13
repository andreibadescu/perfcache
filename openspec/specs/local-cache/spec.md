# local-cache Specification

## Purpose

The in-process L1 cache: byte-bounded W-TinyLFU eviction, expiry, one load per key with errors delivered to every waiter, and stale values served during a background refresh.

## Requirements

### Requirement: Bounded memory with frequency-aware eviction

The L1 cache SHALL never hold more than its configured weight capacity, and SHALL
use W-TinyLFU admission so that frequently read keys are kept over keys read once.

#### Scenario: Capacity is never exceeded

- **WHEN** 16 threads insert 10 times more weight than the configured capacity
- **THEN** the total weight reported by the cache never exceeds the capacity
- **AND** every entry still present returns the value last written for its key

#### Scenario: Hot keys survive a one-time scan

- **WHEN** 1,000 keys are each read 100 times and then 1,000,000 distinct cold keys are read once
- **THEN** at least 95% of the 1,000 hot keys are still cached

### Requirement: Expiry

The L1 cache SHALL NOT return an entry after its time to live has passed.

#### Scenario: Expired entry is not served

- **WHEN** a key is stored with a 50 ms TTL and read 60 ms later on a controllable clock
- **THEN** the read is a miss and the entry is removed

### Requirement: One load per key

`get_or_load` SHALL run at most one loader per key at a time and give its result to
every caller waiting on that key.

#### Scenario: Concurrent misses trigger one load

- **WHEN** 1,000 tasks call `get_or_load` for the same missing key and the loader takes 20 ms
- **THEN** the loader runs exactly once and all 1,000 tasks receive its value

#### Scenario: Loader failure reaches every waiter

- **WHEN** the loader for a key returns an error while 100 tasks wait on it
- **THEN** all 100 tasks receive the error, nothing is cached
- **AND** the next call for that key runs the loader again

### Requirement: Stale-while-revalidate

When an entry is past its refresh time but within its stale window, `get_or_load`
SHALL return the current value at once and refresh it in the background, once.

#### Scenario: Stale value is served during refresh

- **WHEN** 100 tasks read a key that is past its refresh time and the loader takes 20 ms
- **THEN** every task receives the old value without waiting for the loader
- **AND** the loader runs once and later reads return the new value

### Requirement: L1 capacity bounds real allocations under churn

The L1 cache SHALL count its tables and eviction policy as allocated, together
with every entry's weight, and SHALL keep that total within its capacity outside a
table rebuild, however long it churns.

#### Scenario: L1 memory stays under its capacity under churn

- **WHEN** a bounded L1 is filled 20 times over its capacity
- **THEN** its entries' weights plus its real table and policy allocations never exceed the capacity

#### Scenario: L1 table stops growing at steady state

- **WHEN** a full L1 keeps replacing entries of the same size
- **THEN** its table allocation after 20 times its capacity in writes equals the allocation after 2 times

### Requirement: Small caches stay within their capacity

A cache SHALL use no more memory than its capacity from the moment it is created,
whatever its capacity and requested shard count.

#### Scenario: Small capacity stays within bounds

- **WHEN** caches are built with capacities from 256 bytes to 64 KiB, with the default and with 64 requested shards
- **THEN** `memory_used` is at most the capacity when empty and after writes that overflow it

#### Scenario: Requested shards are capped for small capacities

- **WHEN** a cache of 128 KiB is built with 64 requested shards
- **THEN** it uses 2 shards, so each gets 64 KiB

### Requirement: Read buffers count against the capacity

Each L1 shard's read buffer SHALL count in `memory_used` and against the shard's
capacity, sized so that small caches still fit.

#### Scenario: Read buffers are counted

- **WHEN** an empty cache of 1 MiB with 16 shards reports its memory
- **THEN** `memory_used` includes 16 read buffers of 256 slots, 32 KiB, and stays at or under the capacity

#### Scenario: Small caches still fit with their read buffers

- **WHEN** caches from 256 bytes to 64 KiB are filled past their capacity
- **THEN** `memory_used`, read buffers included, never exceeds the capacity

### Requirement: One implementation of the memory rules

The L1 cache and the L2 server SHALL account memory, grow and rebuild tables and
fit their policies through one shared implementation.

#### Scenario: Both caches keep their memory guarantees through the shared code

- **WHEN** the L1 and L2 churn and small-capacity tests run against the shared implementation
- **THEN** they pass unchanged, and the benchmark's hit rates match the last reviewed run

#### Scenario: No long-function exceptions remain

- **WHEN** the workspace is linted
- **THEN** it passes with no `clippy::too_many_lines` exception left in the code
