// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parse warnings.

use core::fmt;

use crate::span::Span;

/// Something the text says that it probably does not mean, and where.
///
/// A warning never changes what the text reads as: the statement reads
/// exactly as it would without it (RFC 0002, "Parser implementation").
/// Warnings come back with the statement they belong to, in
/// [`Parsed::warnings`](crate::Parsed::warnings).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Warning {
    kind: WarningKind,
    span: Span,
}

/// What a warning is about.
///
/// Each kind has a message name ([`WarningKind::message_name`]), so that
/// once messages exist it can be switched off by name, as with
/// `Off[Syntax::newl]` in Mathematica (RFC 0002, "Deliberate deviations").
/// Until then a caller filters warnings by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WarningKind {
    /// An argument left out: `f[a,]` is `f[a, Null]` and `{,}` is
    /// `{Null, Null}`. Mathematica warns too (`Syntax::com`).
    EmptyArgument,
    /// Two factors on different lines inside brackets, read as a product:
    /// `(a` ⏎ `b)` is `a*b`, as in Mathematica, which reads it silently
    /// (RFC 0002, deviation 6). Writing `*` silences it.
    LineBreakProduct,
}

impl Warning {
    pub(crate) fn new(kind: WarningKind, span: Span) -> Warning {
        Warning { kind, span }
    }

    /// What the warning is about.
    pub fn kind(&self) -> WarningKind {
        self.kind
    }

    /// Where: the place where something seems to be missing, between two
    /// tokens. The span covers the space between them, so it may be empty.
    pub fn span(&self) -> Span {
        self.span
    }
}

impl WarningKind {
    /// The warning's message name, as `(symbol, tag)`: `("Syntax", "com")`
    /// stands for `Syntax::com`. The names are Mathematica's, which has
    /// these messages too.
    ///
    /// ```
    /// use rtm_lang::WarningKind;
    ///
    /// assert_eq!(WarningKind::LineBreakProduct.message_name(), ("Syntax", "newl"));
    /// ```
    pub fn message_name(self) -> (&'static str, &'static str) {
        match self {
            WarningKind::EmptyArgument => ("Syntax", "com"),
            WarningKind::LineBreakProduct => ("Syntax", "newl"),
        }
    }
}

impl fmt::Display for WarningKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            WarningKind::EmptyArgument => "an argument is left out and reads as `Null`",
            WarningKind::LineBreakProduct => {
                "the line break between these factors reads as multiplication; \
                 write `*` if a product is meant"
            }
        })
    }
}

impl fmt::Display for Warning {
    /// The message, without the position: callers that have the source
    /// text add the line and column with [`Span::line_col`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.kind, f)
    }
}
