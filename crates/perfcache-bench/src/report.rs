//! The Markdown report built from the JSON results of one run.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

use crate::suites::{READ_RATIO, ZIPF_S};

const TARGETS: [&str; 4] = ["perfcache", "redis", "valkey", "dragonfly"];

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(f64::NAN)
}

fn spread(values: &[f64]) -> (f64, f64) {
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (min, max)
}

fn order(result: &Value) -> usize {
    let target = text(result, "target");
    TARGETS
        .iter()
        .position(|t| *t == target)
        .unwrap_or(TARGETS.len())
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn num(value: &Value, key: &str) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn column(rows: &[Value], key: &str) -> Vec<f64> {
    rows.iter().map(|row| num(row, key)).collect()
}

/// Reads every result in `dir` and renders the report. Returns the report and the
/// number of failed runs.
pub(crate) fn render(dir: &Path) -> Result<(String, usize), Box<dyn std::error::Error>> {
    let (env, results) = load(dir)?;
    let failures: Vec<&Value> = results.iter().filter(|r| failure(r).is_some()).collect();
    let mut out = String::from("# perfcache benchmark report\n\n");
    out.push_str("Numbers compare systems on one machine under equal limits. They are not absolute figures.\n\n");
    environment(&mut out, &env);
    latency(&mut out, &results);
    stampede(&mut out, &results);
    efficiency(&mut out, &results);
    failed_targets(&mut out, &failures);
    Ok((out, failures.len()))
}

/// Reads `env.json` and every result in `dir`, sorted by target.
fn load(dir: &Path) -> Result<(Value, Vec<Value>), Box<dyn std::error::Error>> {
    let mut results: Vec<Value> = Vec::new();
    let mut env = Value::Null;
    let mut paths: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    paths.sort();
    for path in paths
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
    {
        let value: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        if path.file_name().is_some_and(|n| n == "env.json") {
            env = value;
        } else {
            results.push(value);
        }
    }
    results.sort_by_key(order);
    Ok((env, results))
}

/// A failed result's reason. Reasons quote container logs, whose "service | line"
/// prefix would split a table cell.
fn failure(result: &Value) -> Option<String> {
    result
        .get("failed")
        .and_then(Value::as_str)
        .map(|reason| reason.replace('|', "/"))
}

fn of_suite<'a>(results: &'a [Value], name: &'a str) -> impl Iterator<Item = &'a Value> {
    results.iter().filter(move |r| text(r, "suite") == name)
}

fn environment(out: &mut String, env: &Value) {
    out.push_str("## Environment\n\n| Item | Value |\n| --- | --- |\n");
    if let Some(items) = env.as_object() {
        for (key, value) in items {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            let _ = writeln!(out, "| {key} | {} |", value.replace('|', "/"));
        }
    }
}

fn latency(out: &mut String, results: &[Value]) {
    out.push_str("\n## Read latency, open loop\n\n");
    if let Some(first) = of_suite(results, "latency").find_map(|r| r.get("latency")) {
        let repeats = first
            .get("repeats")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let _ = writeln!(
            out,
            "Zipf s = {ZIPF_S} over {} keys, values 100 to 1,000 bytes, {:.0}% reads, {:.0} requests/s for {:.0} s, {repeats} repeats. \
             Latency runs from each request's scheduled start. Values are the median of the repeats; the spread is the p99 range. \
             Start lag is how late the load generator itself started requests. \
             perfcache reads that hit an L1 are answered in process on the generator thread, as an application reads its cache, and the in-process column shows their share. \
             Every request that needs the network, for every target, starts as a Tokio task; the harness floor is the measured time from spawning such a task to its first run, \
             so network latencies near it measure the harness, not the target.\n",
            num(first, "keys"),
            READ_RATIO * 100.0,
            num(first, "rate"),
            num(first, "duration_s"),
        );
    }
    out.push_str("| Target | p50 µs | p99 µs | p999 µs | Throughput req/s | p99 spread µs | Reads in process | Read misses | Errors | Start lag p999 µs | Harness floor p50 / p99 µs |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for r in of_suite(results, "latency") {
        let rows = r.pointer("/latency/repeats").and_then(Value::as_array);
        match (rows, failure(r)) {
            (Some(rows), None) => {
                let (low, high) = spread(&column(rows, "p99_us"));
                let sum = |key| column(rows, key).iter().sum::<f64>();
                let _ = writeln!(
                    out,
                    "| {} | {:.1} | {:.1} | {:.1} | {:.0} | {low:.1}–{high:.1} | {:.1}% | {:.2}% | {} | {:.1} | {:.1} / {:.1} |",
                    text(r, "target"),
                    median(column(rows, "p50_us")),
                    median(column(rows, "p99_us")),
                    median(column(rows, "p999_us")),
                    median(column(rows, "throughput")),
                    100.0 * sum("in_process") / sum("reads").max(1.0),
                    100.0 * sum("read_misses") / sum("reads").max(1.0),
                    sum("errors"),
                    median(column(rows, "start_lag_p999_us")),
                    median(column(rows, "floor_p50_us")),
                    median(column(rows, "floor_p99_us"))
                );
            }
            (_, reason) => {
                let _ = writeln!(
                    out,
                    "| {} | failed: {} | | | | | | | | | |",
                    text(r, "target"),
                    reason.unwrap_or_default()
                );
            }
        }
    }
}

fn stampede(out: &mut String, results: &[Value]) {
    out.push_str("\n## Stampede: data source calls\n\n");
    out.push_str("1,000 readers read one hot key from 100 ms before its 1 s TTL ends until 500 ms after. The simulated data source takes 2 ms per load. perfcache runs 4 application instances with `get_or_load`; the others use plain cache-aside.\n\n");
    out.push_str(
        "| Target | Method | Calls per expiry, median | Range |\n| --- | --- | --- | --- |\n",
    );
    for r in of_suite(results, "stampede") {
        match (r.get("stampede"), failure(r)) {
            (Some(s), None) => {
                let calls: Vec<f64> = s
                    .get("calls")
                    .and_then(Value::as_array)
                    .map_or_default(|c| c.iter().filter_map(Value::as_f64).collect());
                let (low, high) = spread(&calls);
                let _ = writeln!(
                    out,
                    "| {} | {} | {:.0} | {low:.0}–{high:.0} |",
                    text(r, "target"),
                    text(s, "method"),
                    median(calls)
                );
            }
            (_, reason) => {
                let _ = writeln!(
                    out,
                    "| {} | failed: {} | | |",
                    text(r, "target"),
                    reason.unwrap_or_default()
                );
            }
        }
    }
}

fn efficiency(out: &mut String, results: &[Value]) {
    out.push_str("\n## Hit rate per MB\n\n");
    let split = of_suite(results, "efficiency")
        .find_map(|r| r.pointer("/efficiency/l1_share").and_then(Value::as_u64))
        .map_or_else(
            || "perfcache splits it between 4 application L1 caches and an L2.".to_owned(),
            |share| {
                format!(
                    "perfcache gives each of its 4 application L1 caches 1/{share} of it and its L2 the rest, {:.0}%.",
                    100.0 - 400.0 / share as f64
                )
            },
        );
    let _ = write!(
        out,
        "A Zipf trace replayed with cache-aside at each memory limit. Every target gets the same total budget: {split} "
    );
    out.push_str("Used memory is what each system reports: `used_memory` for the RESP servers, accounted L1 plus L2 bytes for perfcache: its entries plus its hash tables and eviction bookkeeping as allocated. \
        The limits start at 512 MiB because Dragonfly needs at least 256 MiB per thread, 512 MiB with its 2 threads. \
        Where perfcache's hit rate per MiB is below Redis's, two costs explain it: each entry carries more bookkeeping than in Redis, \
        and hot keys are stored again in each of the 4 L1 caches. \
        The ceiling is the best hit rate any cache could reach on the trace: every key's first read misses. \
        A target that used less than 90% of its limit never had to evict, so its row measures footprint, not eviction, and is marked. \
        Refused writes are writes a full target rejected with an out-of-memory error instead of evicting; cache-aside treats them as not stored.\n\n");
    out.push_str("| Limit MiB | Target | Hit rate | Ceiling | Used MiB | Refused writes | Hit rate per configured MiB | Hit rate per used MiB |\n| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    let mut efficiency: Vec<&Value> = of_suite(results, "efficiency").collect();
    efficiency.sort_by_key(|r| {
        (
            r.pointer("/efficiency/limit_mib")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            order(r),
        )
    });
    for r in efficiency {
        match (r.get("efficiency"), failure(r)) {
            (Some(e), None) => {
                let rate = num(e, "hits") / num(e, "requests").max(1.0);
                let used = num(e, "memory_used_bytes") / f64::from(1 << 20);
                let limit = num(e, "limit_mib");
                let ceiling = num(e, "ceiling_hits") / num(e, "requests").max(1.0);
                let evicted = if used >= 0.9 * limit {
                    ""
                } else {
                    " (did not fill its limit)"
                };
                let _ = writeln!(
                    out,
                    "| {limit:.0} | {}{evicted} | {:.2}% | {:.2}% | {used:.1} | {:.0} | {:.3}% | {:.3}% |",
                    text(r, "target"),
                    rate * 100.0,
                    ceiling * 100.0,
                    num(e, "refused_writes"),
                    rate * 100.0 / limit,
                    rate * 100.0 / used.max(0.001)
                );
            }
            (_, reason) => {
                let _ = writeln!(
                    out,
                    "| | {} | failed: {} | | | | | |",
                    text(r, "target"),
                    reason.unwrap_or_default()
                );
            }
        }
    }
}

fn failed_targets(out: &mut String, failures: &[&Value]) {
    out.push_str("\n## Failed targets\n\n");
    if failures.is_empty() {
        out.push_str("None.\n");
    }
    for r in failures {
        let _ = writeln!(
            out,
            "- {} ({}): {}",
            text(r, "target"),
            text(r, "suite"),
            failure(r).unwrap_or_default()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn failure_reasons_keep_every_table_row_aligned() {
        let dir = std::env::temp_dir().join(format!("perfcache-report-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for suite in ["latency", "stampede", "efficiency"] {
            let result = serde_json::json!({
                "target": "valkey",
                "suite": suite,
                "failed": "container exited (3); logs: valkey-1  | broken on purpose",
            });
            std::fs::write(dir.join(format!("valkey-{suite}.json")), result.to_string()).unwrap();
        }
        let rendered = render(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let (report, failures) = rendered.unwrap();

        assert_eq!(failures, 3);
        let tables = report.split("\n\n").filter(|block| block.starts_with('|'));
        for table in tables {
            let columns: Vec<usize> = table.lines().map(|row| row.matches('|').count()).collect();
            assert!(
                columns.iter().all(|&c| c == columns[0]),
                "misaligned table:\n{table}"
            );
        }
        assert!(report.contains("valkey-1  / broken on purpose"));
    }
}
