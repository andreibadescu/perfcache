# Logs that collectors can parse, and an observability page

## Why

The server writes plain-text log lines and serves Prometheus metrics, but the
metrics are listed nowhere in one place, and log collectors such as Grafana
Alloy, Fluent Bit or the OpenTelemetry Collector have to parse free text to get
a level. Operators asked whether they need Loki, Elasticsearch or OpenTelemetry
support in perfcache itself.

## Who benefits

Operators who collect logs and metrics from Kubernetes.

## What changes

- `--log-format text|json` (`PERFCACHE_LOG_FORMAT`, default `text`). In `json`
  each line is one object with `time` (RFC 3339, UTC), `level` and `message`.
- A documentation page, Observability, lists every metric with its type and
  meaning, shows how to collect logs into Loki or Elasticsearch with no change to
  perfcache, and explains why there is no OpenTelemetry SDK: a collector scrapes
  `/metrics` with its Prometheus receiver and reads stderr like any container.
- A test keeps the metric list on that page in step with `/metrics`.

## Out of scope

An OpenTelemetry SDK, traces, request-latency histograms in the server (the
client and the benchmark measure latency where it matters), and the Helm chart's
ServiceMonitor and dashboard, which come with the chart.
