//! `perfcache-bench`: run one suite against one target, record a failure, or
//! render the report. `scripts/bench` drives it inside the benchmark network.

#![expect(
    clippy::cast_precision_loss,
    reason = "statistics convert counts to f64; the counts stay far below 2^52"
)]

mod report;
mod resp;
mod suites;
mod target;
mod workload;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use suites::LatencyOptions;
use target::Target;

const USAGE: &str = "Usage:
  perfcache-bench run --target NAME --host HOST --suite latency|stampede|efficiency --out FILE
                      [--keys N] [--rate N] [--duration-s N] [--repeats N] [--limit-mib N]
  perfcache-bench failed --target NAME --suite NAME --reason TEXT --out FILE
  perfcache-bench report --dir DIR";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let options = match parse(rest) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match command.as_str() {
        "run" => run(&options),
        "failed" => failed(&options),
        "report" => report(&options),
        _ => Err(format!("unknown command {command}").into()),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("perfcache-bench: {e}");
            ExitCode::FAILURE
        }
    }
}

type Options = HashMap<String, String>;
type Error = Box<dyn std::error::Error + Send + Sync>;

fn parse(args: &[String]) -> Result<Options, Error> {
    let mut options = HashMap::new();
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let name = flag
            .strip_prefix("--")
            .ok_or_else(|| format!("expected a flag, got {flag}"))?;
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        options.insert(name.to_owned(), value.clone());
    }
    Ok(options)
}

fn required<'a>(options: &'a Options, name: &str) -> Result<&'a str, Error> {
    options
        .get(name)
        .map(String::as_str)
        .ok_or_else(|| format!("missing --{name}").into())
}

fn number<T: std::str::FromStr>(options: &Options, name: &str, default: T) -> Result<T, Error> {
    options.get(name).map_or(Ok(default), |v| {
        v.parse()
            .map_err(|_| format!("--{name} {v:?} is not a number").into())
    })
}

fn write(path: &Path, result: &Value) -> Result<(), Error> {
    std::fs::write(path, serde_json::to_string_pretty(result)?)?;
    Ok(())
}

fn run(options: &Options) -> Result<ExitCode, Error> {
    let (name, host, suite) = (
        required(options, "target")?,
        required(options, "host")?,
        required(options, "suite")?,
    );
    // The latency generator spins on its own thread, so it keeps one CPU to itself;
    // sharing it with a worker made it start requests up to 1.5 ms late.
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = if suite == "latency" {
        cpus.saturating_sub(1).max(1)
    } else {
        cpus
    };
    eprintln!("perfcache-bench: {threads} worker threads on {cpus} CPUs");
    let out = PathBuf::from(required(options, "out")?);
    let keys: u64 = number(options, "keys", 1_000_000)?;
    let limit_mib: u64 = number(options, "limit-mib", 0)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(threads)
        .enable_all()
        .build()?;
    let outcome: Result<Value, Error> = runtime.block_on(async {
        let result = match suite {
            "latency" => {
                let target = Arc::new(Target::connect(name, host, 32 << 20, None).await?);
                let options = LatencyOptions {
                    keys,
                    rate: number(options, "rate", 30_000.0)?,
                    duration: Duration::from_secs(number(options, "duration-s", 10)?),
                    repeats: number(options, "repeats", 5)?,
                };
                let result = suites::latency(target, &options).await?;
                result.check_errors()?;
                result.to_json()
            }
            "stampede" => {
                let target = Arc::new(
                    Target::connect(name, host, 32 << 20, Some(Duration::from_secs(1))).await?,
                );
                suites::stampede(target, 1_000, number(options, "repeats", 5)?)
                    .await?
                    .to_json()
            }
            "efficiency" => {
                if limit_mib == 0 {
                    return Err("--limit-mib is required for the efficiency suite".into());
                }
                // perfcache gets the same total budget: each of its four L1 caches 1/N of
                // it, and the L2, started by scripts/bench, the rest.
                let share: u64 = number(options, "l1-share", 32)?;
                if share < 5 {
                    return Err("--l1-share must be at least 5, leaving the L2 a share".into());
                }
                let l1_bytes = (limit_mib << 20) / share;
                let target = Arc::new(Target::connect(name, host, l1_bytes, None).await?);
                let requests: u64 = number(options, "requests", 1_000_000)?;
                let mut result =
                    suites::efficiency(target, keys, limit_mib, requests / 2, requests)
                        .await?
                        .to_json();
                if name == "perfcache" {
                    result["l1_share"] = json!(share);
                    result["l1_bytes"] = json!(l1_bytes);
                }
                result
            }
            other => return Err(format!("unknown suite {other}").into()),
        };
        Ok(json!({ "target": name, "suite": suite, suite: result }))
    });
    match outcome {
        Ok(result) => {
            write(&out, &result)?;
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            let reason = format!("error during the run: {e}");
            write(
                &out,
                &json!({ "target": name, "suite": suite, "failed": reason }),
            )?;
            eprintln!("perfcache-bench: {name} {suite}: {reason}");
            Ok(ExitCode::FAILURE)
        }
    }
}

fn failed(options: &Options) -> Result<ExitCode, Error> {
    let result = json!({
        "target": required(options, "target")?,
        "suite": required(options, "suite")?,
        "failed": required(options, "reason")?,
    });
    write(Path::new(required(options, "out")?), &result)?;
    Ok(ExitCode::SUCCESS)
}

fn report(options: &Options) -> Result<ExitCode, Error> {
    let dir = PathBuf::from(required(options, "dir")?);
    let (markdown, failures) = report::render(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("report.md"), &markdown)?;
    print!("{markdown}");
    Ok(if failures == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
