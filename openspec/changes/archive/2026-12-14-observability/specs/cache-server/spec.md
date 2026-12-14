# Cache server

## ADDED Requirements

### Requirement: Log format

The server SHALL write its log lines as text by default, or as one JSON object
per line with `time`, `level` and `message` when configured, and SHALL refuse
an unknown format.

#### Scenario: JSON log lines parse

- **WHEN** the server runs with `--log-format json`, a client sends a malformed frame, and the server receives SIGTERM
- **THEN** every line on stderr is a JSON object with an RFC 3339 UTC `time`, a `level` and a `message`, including the startup, bad-frame and drain lines

#### Scenario: Unknown log format exits 2

- **WHEN** the server starts with `--log-format yaml`
- **THEN** it exits 2 and names the setting `log-format`

#### Scenario: Startup errors follow the log format

- **WHEN** the server is started with an invalid setting and `json` given by flag or variable
- **THEN** it exits 2 and its error is one JSON line with level `error` naming the setting
