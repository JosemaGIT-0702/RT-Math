// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `rtm`: command-line REPL and script runner.
//!
//! Reads the command line and picks the mode: the interactive REPL when
//! standard input and output are both a terminal and no file is given,
//! plain mode otherwise. Everything else lives in the `rt_math` library,
//! whose crate docs describe the command.

use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

use rt_math::cli::{self, Command, Input};
use rt_math::plain::{self, Outcome};
use rt_math::repl;
use rt_math::session::Session;

/// Bad command line, or input that could not be read or written.
const USAGE_OR_IO: u8 = 2;

fn main() -> ExitCode {
    let command = match cli::parse(std::env::args_os().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("rtm: {error}\nTry 'rtm --help' for more information.");
            return ExitCode::from(USAGE_OR_IO);
        }
    };
    match command {
        Command::Help => {
            print!("RT-Math {}\n\n{}", env!("CARGO_PKG_VERSION"), cli::HELP);
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("RT-Math {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Command::Run(input) => run(&input),
    }
}

fn run(input: &Input) -> ExitCode {
    // A person at a terminal gets the REPL; files and pipes, plain mode.
    if *input == Input::Stdin && io::stdin().is_terminal() && io::stdout().is_terminal() {
        return interactive();
    }
    let (src, origin) = match read(input) {
        Ok(read) => read,
        Err((origin, error)) => {
            eprintln!("rtm: {origin}: {error}");
            return ExitCode::from(USAGE_OR_IO);
        }
    };
    let mut session = Session::new();
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut err = io::stderr().lock();
    let outcome = plain::run(&mut session, &src, &origin, &mut out, &mut err).and_then(|outcome| {
        out.flush()?;
        Ok(outcome)
    });
    match outcome {
        Ok(Outcome::Done) => ExitCode::SUCCESS,
        Ok(Outcome::Failed) => ExitCode::FAILURE,
        Ok(Outcome::Quit(code)) => ExitCode::from(code),
        // The reader went away (`rtm file | head`): nothing left to do.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rtm: cannot write the output: {error}");
            ExitCode::from(USAGE_OR_IO)
        }
    }
}

fn interactive() -> ExitCode {
    // https://no-color.org: set and not empty means no colors.
    let colors = std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty());
    match repl::run(&mut Session::new(), colors) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("rtm: terminal error: {error}");
            ExitCode::from(USAGE_OR_IO)
        }
    }
}

/// The text to read and the name diagnostics give its origin.
fn read(input: &Input) -> Result<(String, String), (String, io::Error)> {
    match input {
        Input::Stdin => {
            let origin = "<stdin>".to_owned();
            let mut src = String::new();
            match io::stdin().read_to_string(&mut src) {
                Ok(_) => Ok((src, origin)),
                Err(error) => Err((origin, error)),
            }
        }
        Input::File(path) => {
            let origin = path.display().to_string();
            match std::fs::read_to_string(path) {
                Ok(src) => Ok((src, origin)),
                Err(error) => Err((origin, error)),
            }
        }
    }
}
