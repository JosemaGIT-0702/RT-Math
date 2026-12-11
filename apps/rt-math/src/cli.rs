// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Command-line arguments.
//!
//! Written by hand while `rtm` has three options; the first subcommand
//! (`rtm add`, Phase 3) brings in an argument parser.

use core::fmt;
use std::ffi::OsString;
use std::path::PathBuf;

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `--help`: print the usage text.
    Help,
    /// `--version`: print the version.
    Version,
    /// Read statements from the input.
    Run(Input),
}

/// Where statements come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// Standard input: no file given, or `-`.
    Stdin,
    /// A file.
    File(PathBuf),
}

/// A command line `rtm` does not understand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// An option that does not exist.
    UnknownOption(String),
    /// More than one file.
    TooManyFiles,
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::UnknownOption(option) => write!(f, "unknown option '{option}'"),
            CliError::TooManyFiles => f.write_str("only one file can be given"),
        }
    }
}

impl std::error::Error for CliError {}

/// The usage text, for `--help`.
pub const HELP: &str = "\
Usage: rtm [OPTIONS] [FILE]

Reads statements from FILE, or from standard input when FILE is absent or
'-', and writes each one back in InputForm, one line per statement. Nothing
is evaluated yet (Phase 1). Write FullForm[e] or e // FullForm to see the
full form of e, and TeXForm[e] or e // TeXForm for LaTeX.

Errors and warnings go to standard error as FILE:LINE:COLUMN: ... with the
line they point into.

Options:
  -h, --help     Print this help and exit
  -V, --version  Print the version and exit
  --             Treat what follows as a file name, even if it starts with '-'

Exit status:
  0  every statement was read
  1  a statement could not be read
  2  bad command line, or the input could not be read
  n  a statement Quit[n] or Exit[n]
";

/// Reads the arguments after the program name.
///
/// # Errors
///
/// For an unknown option or more than one file.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, CliError> {
    let mut file = None;
    let mut options_done = false;
    for arg in args {
        let option = if options_done { None } else { arg.to_str() };
        match option {
            Some("-h" | "--help") => return Ok(Command::Help),
            Some("-V" | "--version") => return Ok(Command::Version),
            Some("--") => options_done = true,
            Some(option) if option.starts_with('-') && option != "-" => {
                return Err(CliError::UnknownOption(option.to_owned()));
            }
            _ if file.is_some() => return Err(CliError::TooManyFiles),
            // `-` is standard input, except after `--`.
            _ if option == Some("-") => file = Some(Input::Stdin),
            _ => file = Some(Input::File(PathBuf::from(arg))),
        }
    }
    Ok(Command::Run(file.unwrap_or(Input::Stdin)))
}

#[cfg(test)]
mod tests;
