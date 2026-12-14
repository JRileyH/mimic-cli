//! The `mimic` command line: a front end for a mimic server's HTTP API
//! (https://mimic.unlaunched.dev/docs/api). It reads your own files, sends them with what you ask
//! for, and saves what comes back. It renders and checks nothing itself.
//!
//! ```text
//! cli        the commands and their arguments (clap)
//! commands   what each command does
//! client     requests to the server, and its problems as errors
//! api        the server's answers, as types
//! flow       the wizards: a step at a time, against the server
//! guide      `mimic guide`: how to use the command, for agents, and their skill file
//! ask        a flow's questions at the terminal (inquire; Esc goes back)
//! bundle     your own files, and the files they name by path, sent with a request
//! inputs     inputs as typed (<ref>[:count][=name]), slugs, paths as messages show them
//! out        where --out puts what the server made
//! home       ~/.config/mimic: the key, the host, and anything else the command line keeps
//! style      colour, when the terminal wants it
//! ```

pub mod api;
pub mod ask;
pub mod bundle;
pub mod cli;
pub mod client;
pub mod commands;
pub mod error;
pub mod flow;
pub mod guide;
pub mod home;
pub mod inputs;
pub mod out;
pub mod style;

use std::process::ExitCode;

use clap::Parser;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Parse the command line, run the command, and report any error.
pub fn run() -> ExitCode {
    let cli = cli::Cli::parse();
    let json = cli.json;
    match commands::dispatch(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error::report(&error, json);
            ExitCode::FAILURE
        }
    }
}
