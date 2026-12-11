// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Errors and warnings, and the source line with a caret under the place
//! they point at.

use core::fmt;

use rtm_lang::{ParseError, Span, Warning};
use unicode_width::UnicodeWidthChar;

/// An error or a warning about the text of a submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Whether reading stopped.
    pub severity: Severity,
    /// The message name, as `(symbol, tag)`: `("Syntax", "com")`.
    pub name: (&'static str, &'static str),
    /// What is wrong, in a sentence without the position.
    pub message: String,
    /// Where, in the submission's text.
    pub span: Span,
}

/// Whether a diagnostic stopped reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Reading stopped here.
    Error,
    /// The text reads, but probably not as meant.
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        })
    }
}

/// The source line a diagnostic points into, ready to print above its
/// caret line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet<'s> {
    /// Line of the span's start, counted from 1.
    pub line: usize,
    /// Column of the span's start, in characters, counted from 1.
    pub column: usize,
    /// That whole line, without its line break.
    pub text: &'s str,
    /// Spaces up to the span, then carets under it on this line (one for
    /// an empty span). Spaces and carets follow how wide a terminal draws
    /// each character: two columns for `日`, none for a combining accent.
    /// Tabs in `text` are copied, so the caret lines up however wide the
    /// terminal draws a tab.
    pub caret: String,
}

impl Diagnostic {
    /// The diagnostic for a parse error.
    pub fn from_error(error: &ParseError) -> Diagnostic {
        Diagnostic {
            severity: Severity::Error,
            name: error.kind().message_name(),
            message: error.to_string(),
            span: error.span(),
        }
    }

    /// The diagnostic for a parse warning.
    pub fn from_warning(warning: &Warning) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            name: warning.kind().message_name(),
            message: warning.to_string(),
            span: warning.span(),
        }
    }

    /// The message name as written: `Syntax::com`.
    pub fn message_name(&self) -> String {
        format!("{}::{}", self.name.0, self.name.1)
    }

    /// The line of `src` the diagnostic points into, with its caret line.
    /// `src` must be the text the diagnostic's span is about.
    ///
    /// A span over several lines gets carets to the end of its first line.
    pub fn snippet<'s>(&self, src: &'s str) -> Snippet<'s> {
        let start = self.span.start;
        let line_start = src[..start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = src[start..].find('\n').map_or(src.len(), |i| start + i);
        let text = src[line_start..line_end]
            .strip_suffix('\r')
            .unwrap_or(&src[line_start..line_end]);
        let (line, column) = self.span.line_col(src);

        let mut caret = String::new();
        for c in src[line_start..start].chars() {
            match c {
                '\t' => caret.push('\t'),
                c => caret.extend(std::iter::repeat_n(' ', column_width(c))),
            }
        }
        let end = self.span.end.min(line_start + text.len()).max(start);
        let width: usize = src[start..end].chars().map(column_width).sum();
        caret.extend(std::iter::repeat_n('^', width.max(1)));
        Snippet {
            line,
            column,
            text,
            caret,
        }
    }
}

/// How many columns a terminal draws `c` in; control characters, which
/// it does not draw, take none.
fn column_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

#[cfg(test)]
mod tests;
