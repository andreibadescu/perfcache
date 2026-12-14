# Tasks: parseable logs and an observability page

## 1. Logs

- [x] 1.1 Write failing tests for JSON log lines and an unknown format, then add `--log-format`

## 2. Docs

- [x] 2.1 Write the Observability page and a failing test that every metric is on it, then complete the page

## 3. Verification

- [x] 3.1 Run `./check`, verify each scenario and record the evidence

## 4. Repairs

- [ ] R1 Make the Alloy, Fluent Bit and OpenTelemetry Collector examples run as written, apply the log format before other settings are checked, read the test's log until it closes, and check each metric's row and type

## Evidence

- PASS | JSON log lines parse | json_log_lines_parse (perfcache-cli tests/server.rs) at b40ebf5: `perfcache server --log-format json`, a malformed frame, SIGTERM | every stderr line parses with serde_json and has a 24-character RFC 3339 UTC time ending in Z, a level of info, warn or debug, and a message; the messages include the startup, "closing after bad frame", drain and "all connections drained" lines; with the CLI not applying the format in a disposable copy the test fails. Unit test json_lines_have_utc_times_and_escaped_text checks 1970-01-01, 2000-02-29, 2023-11-14 and 2100-02-28 against Python's datetime, and escaping of quotes, backslashes and newlines
- PASS | Unknown log format exits 2 | unknown_log_format_exits_2 | `perfcache server --log-format yaml` exits 2 with "invalid setting log-format" and "text or json" on stderr
- PASS | Every metric is documented | every_metric_is_documented (perfcache-cli tests/commands.rs) | all 16 metric names served by /metrics appear in backticks on docs/src/observability.md; with perfcache_connections_refused_total removed from the page in a disposable copy the test fails naming it
- PASS | Log collection is explained | docs/src/observability.md, built by scripts/docs | Grafana Alloy to Loki with the level parsed from JSON, Fluent Bit to Elasticsearch, and an OpenTelemetry Collector with its Prometheus and file log receivers exporting OTLP, all without changes to perfcache, plus why there is no SDK. ./check exit 0 with 161 tests in 19 suites
