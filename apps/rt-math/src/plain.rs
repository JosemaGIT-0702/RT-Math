// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Plain mode, for a file or piped input: no prompts and no colors, one
//! line of output per statement, errors and warnings on their own stream.

use std::io::{self, Write};

use crate::diagnostic::Diagnostic;
use crate::session::{Event, Session};

/// How a plain run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Every statement was read.
    Done,
    /// A statement could not be read; the statements before it were
    /// written.
    Failed,
    /// A statement asked to quit with this exit code.
    Quit(u8),
}

/// Reads every statement of `src` and writes each one's text as a line
/// of `out`. Errors and warnings go to `err` as
/// `origin:line:column: severity: Name::tag: message`, followed by the
/// source line and a caret under the place they point at. `out` is
/// flushed before each of them, so that both appear in order when they
/// go to the same terminal.
///
/// # Errors
///
/// When writing to `out` or `err` fails.
pub fn run(
    session: &mut Session,
    src: &str,
    origin: &str,
    out: &mut impl Write,
    err: &mut impl Write,
) -> io::Result<Outcome> {
    for event in session.submit(src) {
        match event {
            Event::Output(output) => {
                for warning in &output.warnings {
                    out.flush()?;
                    write_diagnostic(err, warning, src, origin)?;
                }
                writeln!(out, "{}", output.text)?;
            }
            Event::Error(error) => {
                out.flush()?;
                write_diagnostic(err, &error, src, origin)?;
                return Ok(Outcome::Failed);
            }
            Event::Quit(code) => return Ok(Outcome::Quit(code)),
        }
    }
    Ok(Outcome::Done)
}

fn write_diagnostic(
    err: &mut impl Write,
    diagnostic: &Diagnostic,
    src: &str,
    origin: &str,
) -> io::Result<()> {
    let snippet = diagnostic.snippet(src);
    writeln!(
        err,
        "{origin}:{}:{}: {}: {}: {}",
        snippet.line,
        snippet.column,
        diagnostic.severity,
        diagnostic.message_name(),
        diagnostic.message,
    )?;
    writeln!(err, "  {}", snippet.text)?;
    writeln!(err, "  {}", snippet.caret)?;
    err.flush()
}
