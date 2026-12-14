# Documentation

## ADDED Requirements

### Requirement: Observability is documented

The documentation SHALL list every metric the server exposes and explain how to
collect its logs and metrics without changes to perfcache.

#### Scenario: Every metric is documented

- **WHEN** a test reads `/metrics` from a running server
- **THEN** every metric in it has a row on the Observability page with the type the server declares

#### Scenario: An undocumented metric fails the check

- **WHEN** a metric's row is missing from the Observability page, or gives another type than the server declares
- **THEN** the test fails and names the missing row

#### Scenario: Log collection is explained

- **WHEN** a reader opens the Observability page
- **THEN** it shows how to send the logs to Loki and to Elasticsearch, and how an OpenTelemetry Collector takes the metrics and logs, without any change to perfcache
