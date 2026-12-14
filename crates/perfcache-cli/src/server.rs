//! `perfcache server`: run the L2 server until SIGTERM or SIGINT.

use std::process::ExitCode;

use perfcache_server::log::log;
use perfcache_server::{Config, Server};
use tokio::signal::unix::{SignalKind, signal};

/// Runs the server with these settings. Exits 0 after a drain, 1 if it cannot
/// listen and 2 for an invalid setting.
pub(crate) fn main(args: impl IntoIterator<Item = String>) -> ExitCode {
    let args: Vec<String> = args.into_iter().collect();
    let env = |name: &str| std::env::var(name).ok();
    // Set before the other settings are checked, so their errors are in that format.
    perfcache_server::log::set_format(Config::requested_log_format(&args, env));
    let config = match Config::from_sources(args, env) {
        Ok(Some(config)) => config,
        Ok(None) => {
            print!("{}", Config::usage());
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            log("error", &e.to_string());
            return ExitCode::from(2);
        }
    };
    // available_parallelism honours a container's CPU quota, so the runtime does not
    // start more busy threads than the quota allows and get throttled.
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(threads)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            log("error", &format!("cannot start the runtime: {e}"));
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(run(config))
}

async fn run(config: Config) -> ExitCode {
    let (Ok(mut terminate), Ok(mut interrupt)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        log("error", "cannot install signal handlers");
        return ExitCode::FAILURE;
    };
    let server = match Server::start(config).await {
        Ok(server) => server,
        Err(e) => {
            log("error", &format!("cannot listen: {e}"));
            return ExitCode::FAILURE;
        }
    };
    tokio::select! {
        _ = terminate.recv() => log("info", "SIGTERM received"),
        _ = interrupt.recv() => log("info", "SIGINT received"),
    }
    server.shutdown();
    let drained = server.wait().await;
    log(
        "info",
        if drained {
            "all connections drained, exiting"
        } else {
            "exiting after the drain timeout"
        },
    );
    ExitCode::SUCCESS
}
