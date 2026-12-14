# Tasks: parseable logs and an observability page

## 1. Logs

- [x] 1.1 Write failing tests for JSON log lines and an unknown format, then add `--log-format`

## 2. Docs

- [x] 2.1 Write the Observability page and a failing test that every metric is on it, then complete the page

## 3. Verification

- [x] 3.1 Run `./check`, verify each scenario and record the evidence

## 4. Repairs

- [x] R1 Make the Alloy, Fluent Bit and OpenTelemetry Collector examples run as written, apply the log format before other settings are checked, read the test's log until it closes, and check each metric's row and type

## Evidence

- PASS | JSON log lines parse | json_log_lines_parse (perfcache-cli tests/server.rs) at b40ebf5: `perfcache server --log-format json`, a malformed frame, SIGTERM | every stderr line parses with serde_json and has a 24-character RFC 3339 UTC time ending in Z, a level of info, warn or debug, and a message; the messages include the startup, "closing after bad frame", drain and "all connections drained" lines; with the CLI not applying the format in a disposable copy the test fails. Unit test json_lines_have_utc_times_and_escaped_text checks 1970-01-01, 2000-02-29, 2023-11-14 and 2100-02-28 against Python's datetime, and escaping of quotes, backslashes and newlines
- PASS | Unknown log format exits 2 | unknown_log_format_exits_2 | `perfcache server --log-format yaml` exits 2 with "invalid setting log-format" and "text or json" on stderr
- PASS | Every metric is documented | every_metric_is_documented (perfcache-cli tests/commands.rs) at 69b8258 | each of the 16 metrics served by /metrics has a table row on docs/src/observability.md with the type from its `# TYPE` line; with perfcache_connections_refused_total removed from the page in a disposable copy the test fails naming it
- PASS | Log collection is explained | docs/src/observability.md at 69b8258; the Alloy block run through `alloy validate` (Grafana Alloy v1.23.0, checksum verified); the OpenTelemetry block through `otelcol-contrib validate` and then run on a CRI-format fixture under /var/log/pods/<ns>_<pod>_<uid>/perfcache/ with a debug exporter (Collector Contrib v0.167.0) | Alloy validates; the Collector validates and the record carries k8s.pod.name, the parsed level as SeverityText and the JSON body, with no errors or deprecation warnings; the Fluent Bit block follows the reviewer's corrections (a json parser with an RFC 3339 time format and suppress_type_name for Elasticsearch 8) but was not run here, because its package needs libraries the container cannot unpack. ./check exit 0 with 162 tests in 19 suites
- PASS | Startup errors follow the log format | startup_errors_follow_the_log_format at 69b8258: `--shards 3` with PERFCACHE_LOG_FORMAT=json, and with --log-format=json | both exit 2 with one JSON line on stderr, level error, naming the setting shards; before the fix the line was text
- PASS | An undocumented metric fails the check | the disposable-copy runs above | removing perfcache_connections_refused_total from the page makes every_metric_is_documented fail with "no row" for it; a row with another type fails the same way, since the test looks for the name and type together
- PASS | R1 | final review at 7f30dd4 found B1 (Alloy example missing its loki.write block), B2 (Fluent Bit example without a json parser, with a parser time format that would not match, and without suppress_type_name for Elasticsearch 8) and B3 (Collector example without include_file_path), plus D1 (deprecated Collector component names), D2 (startup errors written as text in JSON mode) and D3 (the JSON log test read the log before the reader thread finished); fixed at 69b8258 | the examples are corrected and two of them validated as recorded above; the command applies the requested log format before checking other settings, covered by startup_errors_follow_the_log_format; the test reads the log channel until it closes; the metric test checks rows with types; server.md links the metric list instead of repeating it
