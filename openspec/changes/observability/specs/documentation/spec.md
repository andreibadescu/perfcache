# Documentation

## ADDED Requirements

### Requirement: Observability is documented

The documentation SHALL list every metric the server exposes and explain how to
collect its logs and metrics without changes to perfcache.

#### Scenario: Every metric is documented

- **WHEN** a test reads `/metrics` from a running server
- **THEN** every metric name in it appears on the Observability page

#### Scenario: Log collection is explained

- **WHEN** a reader opens the Observability page
- **THEN** it shows how to send the logs to Loki and to Elasticsearch, and how an OpenTelemetry Collector takes the metrics and logs, without any change to perfcache
