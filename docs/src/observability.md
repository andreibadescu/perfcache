# Observability

The server exposes metrics in the Prometheus text format and writes log lines to
standard error. Both work with the usual collectors as they are: perfcache needs
no Loki, Elasticsearch or OpenTelemetry support of its own.

## Metrics

`GET /metrics` on the HTTP port (`--http-listen`, default `0.0.0.0:7471`):

| Metric | Type | Meaning |
| --- | --- | --- |
| `perfcache_connections` | gauge | Open client connections |
| `perfcache_connections_total` | counter | Client connections accepted |
| `perfcache_connections_refused_total` | counter | Connections refused at `--max-connections` |
| `perfcache_requests_total` | counter | Requests, labelled `op` = `get`, `set`, `del` or `ping` |
| `perfcache_get_hits_total` | counter | `GET` requests that found a value |
| `perfcache_value_too_large_total` | counter | Writes refused for a value over `--max-value-size` |
| `perfcache_frame_errors_total` | counter | Connections closed for a bad or unexpected frame |
| `perfcache_version_refusals_total` | counter | Handshakes refused for an unsupported protocol version |
| `perfcache_invalidations_sent_total` | counter | Invalidations written to clients |
| `perfcache_resets_sent_total` | counter | Resets sent to subscribers too slow to read their invalidations |
| `perfcache_draining` | gauge | 1 while shutting down after SIGTERM |
| `perfcache_memory_bytes` | gauge | Accounted bytes of entries, tables and eviction bookkeeping |
| `perfcache_memory_limit_bytes` | gauge | `--memory-limit` |
| `perfcache_entries` | gauge | Stored entries |
| `perfcache_evictions_total` | counter | Entries evicted to stay under the memory limit |
| `perfcache_admission_rejections_total` | counter | Writes the eviction policy refused because the new key was rarer than the one it would replace |

The hit ratio is `rate(perfcache_get_hits_total[5m]) /
rate(perfcache_requests_total{op="get"}[5m])`. Evictions and admission
rejections are normal once the cache is full. Worth an alert:
`perfcache_resets_sent_total` rising (clients cannot keep up with invalidations
and clear their L1), `perfcache_connections_refused_total` rising (raise
`--max-connections` or find the leak) and `perfcache_frame_errors_total` rising
(a client speaks the protocol wrongly, or something that is not a perfcache
client is connecting).

The two-tier client counts L1 and L2 hits and misses, loader calls,
invalidations, resets and reconnects; `Client::metrics` returns them for your
application to export with its own metrics.

A scrape configuration:

```yaml
scrape_configs:
  - job_name: perfcache
    static_configs:
      - targets: ["perfcache.example.com:7471"]
```

## Logs

The server logs a handful of events: start, refused or misbehaving clients,
accept failures (at most one line a second) and the drain at shutdown. Text is
the default:

```text
1797268509.123 info listening on 0.0.0.0:7470, health and metrics on 0.0.0.0:7471
```

`--log-format json` (`PERFCACHE_LOG_FORMAT=json`) writes one JSON object per
line with the same message, which collectors parse without patterns:

```json
{"time":"2026-12-14T17:15:09.123Z","level":"info","message":"listening on 0.0.0.0:7470, health and metrics on 0.0.0.0:7471"}
```

In Kubernetes the container runtime keeps standard error, and any log agent on
the nodes ships it. Three examples, to adapt to your cluster:

**Loki, with Grafana Alloy.** Keep the perfcache pods, parse the JSON and index
the level:

```alloy
discovery.kubernetes "pods" {
  role = "pod"
}

discovery.relabel "perfcache" {
  targets = discovery.kubernetes.pods.targets
  rule {
    source_labels = ["__meta_kubernetes_pod_label_app_kubernetes_io_name"]
    regex         = "perfcache"
    action        = "keep"
  }
}

loki.source.kubernetes "perfcache" {
  targets    = discovery.relabel.perfcache.output
  forward_to = [loki.process.perfcache.receiver]
}

loki.process "perfcache" {
  stage.json {
    expressions = { level = "level" }
  }
  stage.labels {
    values = { level = "" }
  }
  forward_to = [loki.write.default.receiver]
}
```

**Elasticsearch, with Fluent Bit.** Read the container log files, unwrap the
runtime's format, parse the JSON and index it:

```yaml
pipeline:
  inputs:
    - name: tail
      path: /var/log/containers/perfcache-*.log
      multiline.parser: cri
  filters:
    - name: parser
      match: "*"
      key_name: log
      parser: json
      reserve_data: on
  outputs:
    - name: es
      match: "*"
      host: elasticsearch.example.com
      port: 9200
      logstash_format: on
```

**Any backend, with the OpenTelemetry Collector.** Its Prometheus receiver scrapes
`/metrics` and its file log receiver reads the container logs, and both go out
over OTLP:

```yaml
receivers:
  prometheus:
    config:
      scrape_configs:
        - job_name: perfcache
          static_configs:
            - targets: ["perfcache.example.com:7471"]
  filelog:
    include: [/var/log/pods/*/perfcache/*.log]
    operators:
      - type: container
      - type: json_parser
        severity:
          parse_from: attributes.level
exporters:
  otlphttp:
    endpoint: https://otel.example.com
service:
  pipelines:
    metrics:
      receivers: [prometheus]
      exporters: [otlphttp]
    logs:
      receivers: [filelog]
      exporters: [otlphttp]
```

perfcache has no OpenTelemetry SDK on purpose. The SDK and its exporters would
add a large set of dependencies to a server whose job is to be fast, and a
collector already gets both signals this way. The server records no request
traces; latency is measured where it matters, in the client and in the
[benchmark](benchmarks.md).
