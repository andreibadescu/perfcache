# Design: parseable logs and an observability page

- **Format.** One process-wide setting in a `OnceLock` that `log` reads. The
  command reads `--log-format` or its variable before checking the other
  settings, so an invalid setting is already reported in the chosen format. Text keeps today's `<unix seconds.millis> <level> <message>`.
  JSON writes `{"time":"2026-12-14T17:05:09.123Z","level":"warn","message":"..."}`
  with the message escaped by hand (quotes, backslashes and control characters as
  `\uXXXX`), so the server takes no new dependency. The UTC date comes from the
  days-since-epoch civil calendar conversion, about ten lines.
- **Messages.** The same text in both formats, so searches work across a switch.
  Structured fields per message would mean rewording every call site and gain
  little for a server that logs a handful of events.
- **No OpenTelemetry SDK.** The Rust SDK and its exporters would add a large
  dependency tree to a latency-sensitive server. A collector already gets both
  signals: metrics through its Prometheus receiver, logs from the container's
  stderr.
- **Docs check.** A test starts a server, reads `/metrics`, and checks that every
  metric name appears on the Observability page, so a new metric cannot go
  undocumented.
- **Recovery.** No state.
