// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parse errors.

use core::fmt;

use rtm_core::SymbolError;
use rtm_num::ParseNumberError;

use crate::span::Span;

/// Why the text could not be read, and where.
///
/// Reading stops at the first error (RFC 0002, "Parser implementation").
/// [`is_incomplete`](ParseError::is_incomplete) tells "this is wrong" from
/// "this needs more lines", which is what a REPL asks before reading on.
#[derive(Clone, PartialEq, Eq)]
pub struct ParseError(
    // Boxed, so that every `Result` the recursive parser passes along stays
    // small: errors are rare, the stack space is not.
    Box<Inner>,
);

#[derive(Clone, PartialEq, Eq)]
struct Inner {
    kind: ErrorKind,
    span: Span,
}

impl fmt::Debug for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParseError")
            .field("kind", &self.0.kind)
            .field("span", &self.0.span)
            .finish()
    }
}

/// What went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The input ended while something was still open. More input may
    /// complete it.
    Incomplete(Unclosed),
    /// A character that cannot start a token here, such as a control
    /// character or a non-letter symbol like `€`.
    UnexpectedCharacter(char),
    /// `\[Name]` outside a string, with a name outside RT-Math's list (RFC
    /// 0002, "Named characters"). Names are case-sensitive: `\[alpha]` is
    /// unknown too. Inside a string an unknown name is kept as text.
    UnknownNamedCharacter(Box<str>),
    /// A backslash escape that does not exist, such as `\q` in a string, a
    /// `\:` without four hexadecimal digits, or an escape outside a string
    /// that gives anything but a letter.
    InvalidEscape,
    /// Box syntax such as `\(` outside a string. RT-Math reads plain text
    /// only (RFC 0002, deviation 3).
    BoxSyntax,
    /// A number literal that `rtm-num` rejects, such as `16^^fg` or `2*^x`.
    InvalidNumber(ParseNumberError),
    /// A symbol name with an empty or invalid context part, such as ``a` ``
    /// or ``a`1``.
    InvalidSymbol,
    /// A token that cannot stand here.
    Unexpected {
        /// The token found, as written in messages: `` `)` ``, `a number`.
        found: Box<str>,
        /// What could have stood there instead.
        expected: &'static str,
    },
    /// The symbol table refused a name (in practice only when it is full).
    Symbol(SymbolError),
    /// Brackets or operators nested deeper than the parser's limit
    /// ([`MAX_DEPTH`](crate::MAX_DEPTH)). The parser is recursive, and the
    /// limit keeps it from overflowing the stack.
    TooDeep,
}

/// What was left open when the input ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Unclosed {
    /// A string: `"abc`.
    String,
    /// A comment: `(* abc`.
    Comment,
    /// A line continuation: a backslash at the very end of the input.
    LineContinuation,
    /// Square brackets: `f[a`.
    Bracket,
    /// Curly braces: `{a`.
    Brace,
    /// Parentheses: `(a`.
    Paren,
    /// Part brackets: `e[[1`.
    Part,
    /// Association brackets: `<|a -> 1`.
    Association,
    /// An operator still waiting for what follows it: `a +`, `f /: g`.
    Operator,
}

impl ParseError {
    pub(crate) fn new(kind: ErrorKind, span: Span) -> ParseError {
        ParseError(Box::new(Inner { kind, span }))
    }

    /// What went wrong.
    pub fn kind(&self) -> &ErrorKind {
        &self.0.kind
    }

    /// Where: the offending text, or for incomplete input the part that is
    /// still open.
    pub fn span(&self) -> Span {
        self.0.span
    }

    /// Whether the input only ended too early, so that more lines may
    /// complete it.
    pub fn is_incomplete(&self) -> bool {
        matches!(self.0.kind, ErrorKind::Incomplete(_))
    }
}

impl ErrorKind {
    /// The error's message name, as `(symbol, tag)`, named as
    /// Mathematica's messages for the same kind of error are (checked with
    /// Mathematica 15): `Syntax::sntxi` for incomplete input,
    /// `Syntax::stresc` for a bad escape, `Syntax::sntufn` for an unknown
    /// named character, and `Syntax::sntx` for everything else.
    ///
    /// ```
    /// use rtm_lang::{Contexts, parse};
    ///
    /// let ctx = Contexts::default();
    /// assert_eq!(parse("f[x", &ctx).unwrap_err().kind().message_name(), ("Syntax", "sntxi"));
    /// assert_eq!(parse("f[x]]", &ctx).unwrap_err().kind().message_name(), ("Syntax", "sntx"));
    /// ```
    pub fn message_name(&self) -> (&'static str, &'static str) {
        let tag = match self {
            ErrorKind::Incomplete(_) => "sntxi",
            ErrorKind::InvalidEscape => "stresc",
            ErrorKind::UnknownNamedCharacter(_) => "sntufn",
            ErrorKind::UnexpectedCharacter(_)
            | ErrorKind::BoxSyntax
            | ErrorKind::InvalidNumber(_)
            | ErrorKind::InvalidSymbol
            | ErrorKind::Unexpected { .. }
            | ErrorKind::Symbol(_)
            | ErrorKind::TooDeep => "sntx",
        };
        ("Syntax", tag)
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Incomplete(Unclosed::String) => f.write_str("the string is not closed"),
            ErrorKind::Incomplete(Unclosed::Comment) => f.write_str("the comment is not closed"),
            ErrorKind::Incomplete(Unclosed::LineContinuation) => {
                f.write_str("the input ends with a line continuation")
            }
            ErrorKind::UnexpectedCharacter(c) => {
                write!(f, "unexpected character {c:?} (U+{:04X})", u32::from(*c))
            }
            ErrorKind::UnknownNamedCharacter(name) => {
                write!(f, "unknown named character \\[{name}]")
            }
            ErrorKind::InvalidEscape => f.write_str("invalid escape sequence"),
            ErrorKind::BoxSyntax => {
                f.write_str("box syntax is not supported; RT-Math reads plain text only")
            }
            ErrorKind::InvalidNumber(e) => write!(f, "invalid number: {e}"),
            ErrorKind::InvalidSymbol => f.write_str("invalid symbol name"),
            ErrorKind::Incomplete(Unclosed::Bracket) => f.write_str("`[` is not closed"),
            ErrorKind::Incomplete(Unclosed::Brace) => f.write_str("`{` is not closed"),
            ErrorKind::Incomplete(Unclosed::Paren) => f.write_str("`(` is not closed"),
            ErrorKind::Incomplete(Unclosed::Part) => f.write_str("`[[` is not closed"),
            ErrorKind::Incomplete(Unclosed::Association) => f.write_str("`<|` is not closed"),
            ErrorKind::Incomplete(Unclosed::Operator) => {
                f.write_str("the input ends before the operator is complete")
            }
            ErrorKind::Unexpected { found, expected } => {
                write!(f, "expected {expected}, found {found}")
            }
            ErrorKind::Symbol(e) => write!(f, "{e}"),
            ErrorKind::TooDeep => f.write_str("the expression is nested too deeply"),
        }
    }
}

impl fmt::Display for ParseError {
    /// The message, without the position: callers that have the source
    /// text add the line and column with [`Span::line_col`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.kind, f)
    }
}

impl std::error::Error for ParseError {}
