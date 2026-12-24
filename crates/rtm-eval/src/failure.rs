// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Failures and messages (RFC 0007, "Messages and failures"; RFC 0002,
//! deviations 4 and 15).
//!
//! A message is named `symbol::tag` and has parameters filling the
//! `` `1` ``, `` `2` ``, … of its text. Every message issued is sent to the
//! caller as an [`Event::Message`](crate::Event::Message), recorded in the
//! session's `$MessageList` and logged in `$MessageFailures`: an **error**
//! as a `Failure`, which is also the value of the call that reported it, a
//! **warning** as a `Warning` of the same layout, the call keeping its
//! value.

use std::borrow::Cow;
use std::fmt;

use rtm_core::{Expr, SymbolId, system};
use rtm_lang::Span;
use rtm_pattern::{PatternError, PatternErrorKind};

use crate::builtins::{MessageText, error};

/// What a message reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Severity {
    /// The call cannot be done: its value is a `Failure` (RFC 0002,
    /// deviation 15), and the message is logged as that `Failure`.
    Error,
    /// Something to know: the value is Mathematica's, and the message is
    /// logged as a `Warning`, laid out as a `Failure`.
    Warning,
}

/// A message, as it is sent while an input is evaluated.
#[derive(Debug, Clone)]
pub struct Message {
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) severity: Severity,
    pub(crate) expr: Expr,
}

impl Message {
    /// Its name as written in the session, `Thread::tdlen`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its text, with the parameters filled in.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether it reports an error or warns.
    pub fn severity(&self) -> Severity {
        self.severity
    }

    /// What it is logged as: a `Failure` for an error, a `Warning` for a
    /// warning.
    pub fn expr(&self) -> &Expr {
        &self.expr
    }
}

impl fmt::Display for Message {
    /// As Mathematica prints it: `Thread::tdlen: Objects of unequal length
    /// in f[{1, 2}, {3}] cannot be combined.`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.text)
    }
}

/// A message to issue: `symbol::tag` with its parameters, and the
/// expression it is about, if any.
#[derive(Debug, Clone)]
pub(crate) struct Failure {
    pub(crate) symbol: SymbolId,
    pub(crate) tag: Cow<'static, str>,
    pub(crate) params: Vec<Expr>,
    /// Where in the source, the `"Location"` of the `Failure`.
    pub(crate) location: Option<Expr>,
    /// The call that failed, the `"Expression"` of the `Failure`.
    pub(crate) expression: Option<Expr>,
}

impl Failure {
    pub(crate) fn new(
        symbol: SymbolId,
        tag: impl Into<Cow<'static, str>>,
        params: impl IntoIterator<Item = Expr>,
    ) -> Failure {
        Failure {
            symbol,
            tag: tag.into(),
            params: params.into_iter().collect(),
            location: None,
            expression: None,
        }
    }

    /// The message's name as an expression, `symbol::tag`.
    pub(crate) fn name(&self) -> Expr {
        Expr::normal(
            system::MessageName,
            [Expr::symbol(self.symbol), Expr::string(&*self.tag)],
        )
    }

    /// The `Failure` value, in Mathematica's layout, with RT-Math's
    /// `"Location"` and `"Expression"` when known:
    /// `Failure["tag", <|"MessageTemplate" :> f::tag, "MessageParameters"
    /// -> {…}, "Location" -> {{2, 3}, {2, 12}}, "Expression" :> call|>]`.
    pub(crate) fn expr(&self) -> Expr {
        self.logged(Severity::Error)
    }

    /// What the message is logged as: the `Failure` for an error, the same
    /// with the head `Warning` for a warning.
    pub(crate) fn logged(&self, severity: Severity) -> Expr {
        let params = Expr::normal(system::List, self.params.iter().cloned());
        let mut rules = vec![
            Expr::normal(
                system::RuleDelayed,
                [Expr::string("MessageTemplate"), self.name()],
            ),
            Expr::normal(system::Rule, [Expr::string("MessageParameters"), params]),
        ];
        if let Some(location) = &self.location {
            rules.push(Expr::normal(
                system::Rule,
                [Expr::string("Location"), location.clone()],
            ));
        }
        if let Some(e) = &self.expression {
            rules.push(Expr::normal(
                system::RuleDelayed,
                [Expr::string("Expression"), e.clone()],
            ));
        }
        let details = Expr::association(rules).expect("rules");
        let head = match severity {
            Severity::Error => system::Failure,
            Severity::Warning => system::Warning,
        };
        Expr::normal(head, [Expr::string(&*self.tag), details])
    }
}

/// The failure for a call of `f` with `given` arguments when `expected`
/// are: Mathematica's `argx`, `argr` or `argrx`.
pub(crate) fn argument_count(f: SymbolId, given: usize, expected: usize) -> Failure {
    let f_ = Expr::symbol(f);
    if expected == 1 {
        Failure::new(f, "argx", [f_, count(given)])
    } else if given == 1 {
        Failure::new(f, "argr", [f_, count(expected)])
    } else {
        Failure::new(f, "argrx", [f_, count(given), count(expected)])
    }
}

/// The failure for a call of `f` with `given` arguments when `min` or more
/// are expected: Mathematica's `argmu` (one given) or `argm`.
pub(crate) fn argument_minimum(f: SymbolId, given: usize, min: usize) -> Failure {
    let f_ = Expr::symbol(f);
    if given == 1 {
        Failure::new(f, "argmu", [f_, count(min)])
    } else {
        Failure::new(f, "argm", [f_, count(given), count(min)])
    }
}

/// The failure for a call of `f` with `given` arguments when `min` to
/// `max` are expected: Mathematica's `argt` (`min` or `max`) or `argb`
/// (between `min` and `max`).
pub(crate) fn argument_range(f: SymbolId, given: usize, min: usize, max: usize) -> Failure {
    let tag = if min + 1 == max { "argt" } else { "argb" };
    let params = [Expr::symbol(f), count(given), count(min), count(max)];
    Failure::new(f, tag, params)
}

/// The messages of malformed patterns, Mathematica's, under the symbols
/// Mathematica issues them for (`General`'s are with the others).
pub(crate) const PATTERN_MESSAGES: &[(SymbolId, &[MessageText])] = &[
    (
        system::Pattern,
        &[
            error(
                "patvar",
                "First element in pattern `1` is not a valid pattern name.",
            ),
            error(
                "patv",
                "Name `1` used for both fixed and variable length patterns.",
            ),
        ],
    ),
    (
        system::Repeated,
        &[
            error(
                "range",
                "Range specification in integers (max or {min, max}) expected at position `1` in `2`.",
            ),
            error("order", "Range out of order in `1`."),
        ],
    ),
    (
        system::Except,
        &[error(
            "lenmod",
            "A variable-length pattern is not allowed as the second argument in `1`.",
        )],
    ),
];

/// The failure for a malformed pattern, with Mathematica's message and
/// parameters (RFC 0007, "Malformed patterns and long matches").
pub(crate) fn pattern_failure(error: &PatternError) -> Failure {
    let (symbol, tag) = error.tag();
    let construct = error.construct().clone();
    let head = || {
        construct
            .head()
            .cloned()
            .unwrap_or_else(|| construct.clone())
    };
    let params = match error.kind() {
        PatternErrorKind::ArgumentCount { given, min, max } => match tag {
            "argx" => vec![head(), count(given)],
            "argr" => vec![head(), count(max)],
            "argrx" => vec![head(), count(given), count(max)],
            _ => vec![head(), count(given), count(min), count(max)],
        },
        PatternErrorKind::RepeatedRange => vec![count(2), construct],
        PatternErrorKind::MixedLength(name) => vec![Expr::symbol(name)],
        PatternErrorKind::TooDeep => vec![],
        _ => vec![construct],
    };
    Failure::new(symbol, tag, params)
}

/// A left side too deep to order definitions by fails as a pattern too
/// deep to analyze does.
impl From<crate::definitions::TooDeep> for Failure {
    fn from(_: crate::definitions::TooDeep) -> Failure {
        Failure::new(system::General, "stack", [])
    }
}

/// `n` as an expression.
pub(crate) fn count(n: usize) -> Expr {
    Expr::from(i64::try_from(n).unwrap_or(i64::MAX))
}

/// Where `span` is in `text`, as Mathematica's `CodeParser` writes a
/// `Source`: `{{line, column}, {line, column}}`, from the first character
/// to the one just past the last, counted from 1.
pub(crate) fn location(text: &str, span: Span) -> Expr {
    let pair = |at: usize| {
        let (line, column) = Span::new(at, at).line_col(text);
        Expr::normal(system::List, [count(line), count(column)])
    };
    Expr::normal(system::List, [pair(span.start), pair(span.end)])
}

/// The text of a message, its `` `n` `` replaced by the `n`th of `params`;
/// a slot without a parameter stays as it is, as in Mathematica.
pub(crate) fn fill(text: &str, params: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let param = (digits > 0 && after[digits..].starts_with('`'))
            .then(|| after[..digits].parse::<usize>().ok())
            .flatten()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| params.get(i));
        match param {
            Some(p) => {
                out.push_str(p);
                rest = &after[digits + 1..];
            }
            None => {
                out.push('`');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use rtm_lang::{Contexts, Span, input_form};

    use super::{fill, location};

    #[test]
    fn fills_slots() {
        let p = ["a + b".to_owned(), "\"s\"".to_owned()];
        assert_eq!(
            fill("first `1` second `2` and `1` again", &p),
            "first a + b second \"s\" and a + b again"
        );
        // Slots without a parameter, and stray backquotes, stay.
        assert_eq!(fill("`1` and `3`", &p[..1]), "a + b and `3`");
        assert_eq!(fill("a ` b `x` `", &p), "a ` b `x` `");
        assert_eq!(fill("", &p), "");
    }

    #[test]
    fn locations_are_codeparser_sources() {
        // CodeParse["x\n  Sin[1, 2]"] gives Source -> {{2, 3}, {2, 12}}.
        let text = "x\n  Sin[1, 2]";
        let at = location(text, Span::new(4, 13));
        let printed = input_form(&at, &Contexts::default()).to_string();
        assert_eq!(printed, "{{2, 3}, {2, 12}}");
    }
}
