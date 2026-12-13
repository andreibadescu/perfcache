//! `perfcache`: run the L2 server or talk to a running one.

mod args;
mod bench;
mod client;
mod commands;
mod server;

use std::ffi::OsString;
use std::fmt::Write as _;
use std::process::ExitCode;

use commands::COMMANDS;

/// Why a command did not succeed. Each kind has its own exit status.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The key does not exist: status 1.
    NotFound,
    /// The command line is wrong: status 2.
    Usage(String),
    /// The server is unreachable, timed out or refused, or input or output failed: status 3.
    Failed(String),
}

fn main() -> ExitCode {
    let args: Result<Vec<String>, OsString> = std::env::args_os()
        .skip(1)
        .map(OsString::into_string)
        .collect();
    let mut args = match args {
        Ok(args) => args.into_iter(),
        Err(arg) => {
            return exit(Failure::Usage(format!(
                "argument {} is not UTF-8",
                arg.display()
            )));
        }
    };
    let Some(name) = args.next() else {
        return exit(Failure::Usage("missing a subcommand".to_owned()));
    };
    match name.as_str() {
        "server" => server::main(args),
        "help" | "--help" | "-h" => {
            print!("{}", usage());
            ExitCode::SUCCESS
        }
        _ => {
            let Some(command) = COMMANDS.iter().find(|c| c.name == name) else {
                return exit(Failure::Usage(format!("unknown subcommand {name:?}")));
            };
            match command.parse(args, |var| std::env::var(var).ok()) {
                Ok(None) => {
                    print!("{}", command.usage());
                    ExitCode::SUCCESS
                }
                Ok(Some(parsed)) => {
                    (command.run)(&parsed).map_or_else(exit, |()| ExitCode::SUCCESS)
                }
                Err(failure) => exit(failure),
            }
        }
    }
}

fn exit(failure: Failure) -> ExitCode {
    match failure {
        Failure::NotFound => ExitCode::from(1),
        Failure::Usage(message) => {
            eprintln!("perfcache: {message}\nRun 'perfcache --help' for usage.");
            ExitCode::from(2)
        }
        Failure::Failed(message) => {
            eprintln!("perfcache: {message}");
            ExitCode::from(3)
        }
    }
}

fn usage() -> String {
    let mut text = String::from(
        "Usage: perfcache COMMAND [OPTIONS] [ARGS]\n\nCommands:\n  server   Run the L2 server until SIGTERM or SIGINT\n",
    );
    for command in COMMANDS {
        let _ = writeln!(text, "  {:<8} {}", command.name, command.about);
    }
    text.push_str(
        "\nRun 'perfcache COMMAND --help' for a command's options.\n\
         Exit status: 0 success, 1 key not found, 2 invalid usage,\n\
         3 server unreachable, timed out or refused, or input or output failed.\n",
    );
    text
}
