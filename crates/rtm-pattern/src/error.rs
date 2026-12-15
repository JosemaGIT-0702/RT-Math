// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Malformed patterns.

use core::fmt;

use rtm_core::{Expr, SymbolId, system};

/// A malformed pattern construct, found when a pattern is analyzed
/// ([`Pattern::new`](crate::Pattern::new)), or a pattern or template too
/// deep for the stack ([`TooDeep`](PatternErrorKind::TooDeep)).
///
/// Mathematica prints a message for most of these and lets the pattern
/// match nothing. RT-Math reports them instead (deviation 15): the evaluator
/// turns the error into a `Failure` with Mathematica's message,
/// [`tag`](PatternError::tag), about [`construct`](PatternError::construct).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    kind: PatternErrorKind,
    construct: Expr,
}

/// What is wrong with a pattern construct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PatternErrorKind {
    /// The construct has the wrong number of arguments: `Blank[1, 2]`,
    /// `Verbatim[]`.
    ArgumentCount {
        /// How many it has.
        given: usize,
        /// The fewest it may have.
        min: usize,
        /// The most it may have.
        max: usize,
    },
    /// The name in `Pattern[name, p]` is not a symbol: `Pattern[f[x], _]`
    /// (`Pattern::patvar`).
    PatternName,
    /// The count of a `Repeated` or `RepeatedNull` is not a nonnegative
    /// integer, `Infinity`, `{n}` or `{min, max}` (`Repeated::range`).
    RepeatedRange,
    /// The count of a `Repeated` or `RepeatedNull` has its minimum above
    /// its maximum: `Repeated[a, {3, 1}]`, `Repeated[a, 0]`
    /// (`Repeated::order`).
    RepeatedOrder,
    /// The second argument of `Except` cannot match exactly one element:
    /// `Except[a, __]`, `Except[a, PatternSequence[]]` (`Except::lenmod`).
    ExceptLength,
    /// An `Optional` directly inside `Pattern`, `PatternTest`, `Condition`,
    /// `Optional`, `Repeated` or `RepeatedNull`, where it can never be
    /// missing: `x:(_:1)`, `(x_:1)?test`, `(x_:1)..` (`General::patop`).
    OptionalPlacement,
    /// One name stands for a single element and for a sequence:
    /// `f[x_, x__]` (`Pattern::patv`).
    MixedLength(SymbolId),
    /// A construct RT-Math does not have yet: `OrderlessPatternSequence`,
    /// `KeyValuePattern`, and `Longest` or `Shortest` with a priority
    /// (`unavail`, under the construct's head).
    Unavailable,
    /// The pattern or template nests too deeply for the stack: the room
    /// check given to [`Pattern::guarded`](crate::Pattern::guarded) or
    /// [`Template::guarded`](crate::Template::guarded) failed
    /// (`General::stack`).
    TooDeep,
}

impl PatternError {
    pub(crate) fn new(kind: PatternErrorKind, construct: &Expr) -> PatternError {
        PatternError {
            kind,
            construct: construct.clone(),
        }
    }

    /// What is wrong.
    pub fn kind(&self) -> PatternErrorKind {
        self.kind
    }

    /// The malformed construct, such as `Blank[1, 2]`; for
    /// [`MixedLength`](PatternErrorKind::MixedLength) the whole pattern,
    /// and for [`TooDeep`](PatternErrorKind::TooDeep) the part where the
    /// room ran out or the whole template.
    pub fn construct(&self) -> &Expr {
        &self.construct
    }

    /// The symbol and tag of Mathematica's message for this error, such as
    /// `(Pattern, "patvar")` for `Pattern::patvar`. Wrong argument counts
    /// use the general tags under the construct's head, as Mathematica
    /// does: `argx` (1 argument expected), `argr` (1 given, `n` expected),
    /// `argrx` (`m` given, `n` expected) and `argt` (`m` or `n` expected).
    pub fn tag(&self) -> (SymbolId, &'static str) {
        let head = || {
            self.construct
                .head()
                .and_then(Expr::as_symbol)
                .unwrap_or(system::Pattern)
        };
        match self.kind {
            PatternErrorKind::ArgumentCount { given, min, max } => {
                let tag = if min != max {
                    "argt"
                } else if min == 1 {
                    "argx"
                } else if given == 1 {
                    "argr"
                } else {
                    "argrx"
                };
                (head(), tag)
            }
            PatternErrorKind::PatternName => (system::Pattern, "patvar"),
            PatternErrorKind::RepeatedRange => (system::Repeated, "range"),
            PatternErrorKind::RepeatedOrder => (system::Repeated, "order"),
            PatternErrorKind::ExceptLength => (system::Except, "lenmod"),
            PatternErrorKind::OptionalPlacement => (system::General, "patop"),
            PatternErrorKind::MixedLength(_) => (system::Pattern, "patv"),
            PatternErrorKind::Unavailable => (head(), "unavail"),
            PatternErrorKind::TooDeep => (system::General, "stack"),
        }
    }
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (head, _) = self.tag();
        let head = head.name();
        let head = head.short();
        match self.kind {
            PatternErrorKind::ArgumentCount { given, min, max } => {
                let s = |n| if n == 1 { "" } else { "s" };
                write!(f, "{head} called with {given} argument{}; ", s(given))?;
                if min == max {
                    let verb = if min == 1 { "is" } else { "are" };
                    write!(f, "{min} argument{} {verb} expected", s(min))
                } else {
                    write!(f, "{min} or {max} arguments are expected")
                }
            }
            PatternErrorKind::PatternName => {
                f.write_str("first element in pattern is not a valid pattern name")
            }
            PatternErrorKind::RepeatedRange => f.write_str(
                "range specification in integers (max or {min, max}) expected in Repeated",
            ),
            PatternErrorKind::RepeatedOrder => f.write_str("range out of order in Repeated"),
            PatternErrorKind::OptionalPlacement => {
                f.write_str("pattern contains an inappropriate optional object")
            }
            PatternErrorKind::ExceptLength => f.write_str(
                "a variable-length pattern is not allowed as the second argument in Except",
            ),
            PatternErrorKind::MixedLength(name) => write!(
                f,
                "name {} used for both fixed and variable length patterns",
                name.name().short()
            ),
            PatternErrorKind::Unavailable => write!(f, "{head} is not available yet"),
            PatternErrorKind::TooDeep => f.write_str("the pattern nests too deeply for the stack"),
        }
    }
}

impl std::error::Error for PatternError {}
