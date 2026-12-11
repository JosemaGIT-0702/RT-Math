// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lines the interactive REPL prints below an input. The input sits
//! after a `<-`, with `In[n]` at its right; each result follows a `->`,
//! green, and an error a red one:
//!
//! ```text
//! <- a + b                                       In[3]
//!    f[c,]
//! -> a + b                                Out[3] · 9 µs
//!    Syntax::com: an argument is left out and reads as `Null`
//!    f[c,]
//!        ^
//! -> f[c, Null]                           Out[4] · 6 µs
//!
//! <- f[x]]                                       In[5]
//! -> Syntax::sntx: expected the end of the statement, found `]`
//!    f[x]]
//!        ^
//! ```
//!
//! `<-` and `->` are written so that fonts with programming ligatures
//! (Fira Code and others) draw them as arrows; each is painted in one
//! color, since a color change inside one would split the ligature. Input,
//! results and messages all start in the same column, so a source line
//! quoted under a message lines up with the line typed.

use core::fmt::Write as _;
use std::time::Duration;

use nu_ansi_term::{Color, Style};
use unicode_width::UnicodeWidthStr;

use crate::diagnostic::{Diagnostic, Snippet};
use crate::session::Output;

/// The prompt before the input's first line.
pub const PROMPT: &str = "<- ";
/// The prompt before each further line of the input: as wide as
/// [`PROMPT`], so the lines align.
pub const CONTINUATION: &str = "   ";
/// The arrow to a result or an error, and the space after it.
const ARROW: &str = "->";
/// What lines without an arrow start with, to reach the same column.
const INDENT: &str = "   ";

/// The color of the input's arrow: the terminal's own text color.
pub const INPUT: Color = Color::Default;
/// The color of quiet text: `In[n]`, times, history hints.
pub const QUIET: Color = Color::DarkGray;

const RESULT: Color = Color::Green;
const WARNING: Color = Color::Yellow;
const ERROR: Color = Color::Red;

/// How to draw: with colors or not, and how wide the terminal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Whether to write ANSI color codes.
    pub colors: bool,
    /// The terminal's width in columns.
    pub width: usize,
}

impl Look {
    fn paint(&self, style: Style, text: &str) -> String {
        if self.colors {
            style.paint(text).to_string()
        } else {
            text.to_owned()
        }
    }
}

/// A result line: a green `->` and the text, with what it is and how long
/// it took at the right, in grey.
///
/// `numbered` adds `Out[n]`; the REPL asks for it when the input held
/// more than one statement, since the prompt shows only the first number.
/// A wrapper's form is shown as Mathematica shows it,
/// `Out[n]//FullForm`. When the text leaves no room on its line, the
/// grey part goes on a line of its own below.
pub fn output(out: &Output, numbered: bool, look: &Look) -> String {
    let mut label = String::new();
    if numbered {
        write!(label, "Out[{}]", out.number).unwrap();
    }
    if let Some(form) = out.wrapper {
        if numbered {
            label.push_str("//");
        }
        label.push_str(form.name());
    }
    if !label.is_empty() {
        label.push_str(" · ");
    }
    label.push_str(&duration(out.elapsed));

    let left = format!("{ARROW} {}", out.text).width();
    let right = label.width();
    let mut line = format!("{} {}", look.paint(RESULT.bold(), ARROW), out.text);
    if left + 2 + right <= look.width {
        line.push_str(&" ".repeat(look.width - left - right));
    } else {
        line.push('\n');
        line.push_str(&" ".repeat(look.width.saturating_sub(right)));
    }
    line.push_str(&look.paint(QUIET.normal(), &label));
    line.push('\n');
    line
}

/// A warning, indented to the input's column: `Syntax::com: message`, then
/// the source line it points into and a caret.
pub fn warning(diagnostic: &Diagnostic, src: &str, look: &Look) -> String {
    let mut text = format!(
        "{INDENT}{}: {}\n",
        look.paint(WARNING.bold(), &diagnostic.message_name()),
        diagnostic.message
    );
    snippet(&mut text, &diagnostic.snippet(src), WARNING, look);
    text
}

/// An error, where the result would be: a red `->` and
/// `Syntax::sntx: message`, then the source line it points into and a
/// caret.
pub fn error(diagnostic: &Diagnostic, src: &str, look: &Look) -> String {
    let mut text = format!(
        "{} {}: {}\n",
        look.paint(ERROR.bold(), ARROW),
        look.paint(ERROR.bold(), &diagnostic.message_name()),
        diagnostic.message
    );
    snippet(&mut text, &diagnostic.snippet(src), ERROR, look);
    text
}

fn snippet(text: &mut String, snippet: &Snippet<'_>, color: Color, look: &Look) {
    writeln!(text, "{INDENT}{}", snippet.text).unwrap();
    writeln!(text, "{INDENT}{}", look.paint(color.bold(), &snippet.caret)).unwrap();
}

/// A duration as people read it: `850 ns`, `12 µs`, `3.4 ms`, `120 ms`,
/// `2.50 s`, `95 s`, with two or three significant digits.
pub fn duration(d: Duration) -> String {
    let nanos = d.as_nanos();
    let seconds = d.as_secs_f64();
    // Each limit is where rounding would make the next unit's text, so
    // that 9.96 µs is `10 µs`, not `10.0 µs`, and 999.6 µs is `1.0 ms`.
    match nanos {
        0..1_000 => format!("{nanos} ns"),
        1_000..9_950 => format!("{:.1} µs", seconds * 1e6),
        9_950..999_500 => format!("{:.0} µs", seconds * 1e6),
        999_500..9_950_000 => format!("{:.1} ms", seconds * 1e3),
        9_950_000..999_500_000 => format!("{:.0} ms", seconds * 1e3),
        999_500_000..9_995_000_000 => format!("{seconds:.2} s"),
        _ => format!("{seconds:.0} s"),
    }
}

#[cfg(test)]
mod tests;
