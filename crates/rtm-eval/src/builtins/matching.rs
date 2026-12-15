// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Matching: `MatchQ`, and the functions that look for the parts of an
//! expression matching a pattern at some levels: `Cases`, `Position`,
//! `Count`, `FreeQ`, `MemberQ` and `DeleteCases` (RFC 0007, "Pattern
//! matching").
//!
//! As in Mathematica, they take `f[expr, pattern, levels, n, Heads ->
//! …]`, with Mathematica's defaults: level 1 and no heads, except for
//! `Position` and `FreeQ`, which look at every level, heads included. The
//! parts are visited depth first, each after its own parts, a head before
//! the arguments; the values of an association are parts. Nothing is
//! evaluated, except the conditions and tests of the pattern. The
//! one-argument operator forms (`Cases[pattern]`) stay as they are, for
//! now.

use std::ops::ControlFlow::{Break, Continue};

use rtm_core::Attribute::Protected;
use rtm_core::{Expr, SymbolId, system};
use rtm_pattern::Pattern;

use super::options::{is_option, limit, options};
use super::replace::rule;
use super::{Builtin, Outcome};
use crate::definitions::Rule;
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_range, count, pattern_failure};
use crate::levels::{self, Levels, Step};

pub(super) const BUILTINS: &[Builtin] = &[
    builtin(system::MatchQ, match_q),
    builtin(system::Cases, cases),
    builtin(system::Position, position),
    builtin(system::Count, count_matches),
    builtin(system::FreeQ, free_q),
    builtin(system::MemberQ, member_q),
    builtin(system::DeleteCases, delete_cases),
];

const fn builtin(symbol: SymbolId, function: super::Function) -> Builtin {
    Builtin {
        symbol,
        attributes: &[Protected],
        messages: &[],
        function: Some(function),
        value: None,
    }
}

/// `MatchQ[expr, pattern]`: whether `pattern` matches `expr`.
fn match_q(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [x, p] = e.args() else {
        return Ok(match e.args().len() {
            1 => Outcome::Unevaluated,
            n => argument_range(system::MatchQ, n, 1, 2).into(),
        });
    };
    let pattern = match Pattern::guarded(p, &ev.room()) {
        Ok(pattern) => pattern,
        Err(error) => return Ok(pattern_failure(&error).into()),
    };
    Ok(truth(matches(ev, &pattern, x)?))
}

/// Whether `pattern` matches `e`: by equality for a pattern without
/// pattern constructs.
fn matches(ev: &mut Evaluator<'_>, pattern: &Pattern, e: &Expr) -> eval::Result<bool> {
    match pattern.literal() {
        Some(literal) => Ok(literal == e),
        None => ev.matches(pattern, e),
    }
}

fn truth(b: bool) -> Outcome {
    Outcome::Value(Expr::symbol(if b { system::True } else { system::False }))
}

/// A call `f[expr, pattern, levels, n, options…]`, read.
struct Search<'e> {
    expr: &'e Expr,
    pattern: &'e Expr,
    levels: Levels,
    /// At most this many parts; `u64::MAX` for all.
    n: u64,
}

impl<'e> Search<'e> {
    /// Reads `e`, a call of `f` whose default levels are `default`; `n` is
    /// taken when `counted`. `None` for the one-argument operator form.
    fn new(
        f: SymbolId,
        e: &'e Expr,
        default: fn(bool) -> Levels,
        heads_default: bool,
        counted: bool,
    ) -> Option<Result<Search<'e>, Failure>> {
        let args = e.args();
        let most = if counted { 4 } else { 3 };
        if args.len() < 2 {
            return match args.len() {
                1 => None,
                n => Some(Err(argument_range(f, n, 1, most))),
            };
        }
        let positional = 2 + args[2..]
            .iter()
            .take(most - 2)
            .take_while(|a| !is_option(a))
            .count();
        Some(Search::read(f, e, positional, default, heads_default))
    }

    fn read(
        f: SymbolId,
        e: &'e Expr,
        positional: usize,
        default: fn(bool) -> Levels,
        heads_default: bool,
    ) -> Result<Search<'e>, Failure> {
        let args = e.args();
        let [heads] = options(f, e, &args[positional..], positional, [system::Heads])?;
        let heads = match heads {
            None => heads_default,
            Some(v) if v.is_symbol(system::True) => true,
            Some(v) if v.is_symbol(system::False) => false,
            Some(v) => return Err(Failure::new(f, "opttf", [Expr::symbol(system::Heads), v])),
        };
        let levels = match args.get(2).filter(|_| positional > 2) {
            None => default(heads),
            Some(spec) => {
                Levels::new(spec, heads).ok_or_else(|| Failure::new(f, "level", [spec.clone()]))?
            }
        };
        let n = match args.get(3).filter(|_| positional > 3) {
            None => u64::MAX,
            Some(n) => limit(n).ok_or_else(|| Failure::new(f, "innf", [e.clone(), count(4)]))?,
        };
        Ok(Search {
            expr: &args[0],
            pattern: &args[1],
            levels,
            n,
        })
    }

    /// Gives `found` what `test` gives for each part it accepts, with the
    /// part's position, until `found` says to stop or `n` were given.
    fn run<T>(
        &self,
        ev: &mut Evaluator<'_>,
        mut test: impl FnMut(&mut Evaluator<'_>, &Expr) -> eval::Result<Option<T>>,
        mut found: impl FnMut(T, &[Step]) -> bool,
    ) -> eval::Result<()> {
        if self.n == 0 {
            return Ok(());
        }
        let guard = ev.stack_guard();
        let mut given = 0;
        // Stopping early or not, the search is over.
        let (Break(()) | Continue(())) =
            self.levels
                .visit(self.expr, &guard, &mut |part, position| {
                    ev.check_abort()?;
                    let Some(value) = test(ev, part)? else {
                        return Ok(Continue(()));
                    };
                    given += 1;
                    if !found(value, position) || given >= self.n {
                        return Ok(Break(()));
                    }
                    Ok(Continue(()))
                })?;
        Ok(())
    }

    /// The pattern, analyzed; `room` is the evaluator's stack check.
    fn pattern(&self, room: &dyn Fn() -> bool) -> Result<Pattern, Failure> {
        Pattern::guarded(self.pattern, room).map_err(|error| pattern_failure(&error))
    }
}

/// Reads a search call, or leaves the function with its outcome.
macro_rules! search {
    ($f:expr, $e:expr, $default:expr, $heads:expr, $counted:expr) => {
        match Search::new($f, $e, $default, $heads, $counted) {
            None => return Ok(Outcome::Unevaluated),
            Some(Err(failure)) => return Ok(failure.into()),
            Some(Ok(search)) => search,
        }
    };
}

/// Leaves the function with the failure, if any.
macro_rules! check {
    ($result:expr) => {
        match $result {
            Ok(value) => value,
            Err(failure) => return Ok(Outcome::Failed(failure)),
        }
    };
}

/// A test that accepts the parts `pattern` matches.
fn matching(
    pattern: &Pattern,
) -> impl FnMut(&mut Evaluator<'_>, &Expr) -> eval::Result<Option<()>> {
    |ev, part| Ok(matches(ev, pattern, part)?.then_some(()))
}

/// `Cases[expr, pattern, levels, n]`: the parts that match, in order;
/// with a rule `lhs -> rhs` or `lhs :> rhs`, the right side for each part
/// the left side matches.
fn cases(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let search = search!(system::Cases, e, Levels::arguments, false, true);
    let mut results = Vec::new();
    if let Some(rule) = rule(search.pattern, &ev.room()) {
        let rule: Rule = check!(rule);
        // A part is taken with the right side for the first match.
        let transform = |ev: &mut Evaluator<'_>, part: &Expr| ev.apply_rule(&rule, part);
        search.run(ev, transform, |value, _| {
            results.push(value);
            true
        })?;
    } else {
        let pattern = check!(search.pattern(&ev.room()));
        let taken = |ev: &mut Evaluator<'_>, part: &Expr| {
            Ok(matches(ev, &pattern, part)?.then(|| part.clone()))
        };
        search.run(ev, taken, |part, _| {
            results.push(part);
            true
        })?;
    }
    Ok(Outcome::Value(Expr::normal(system::List, results)))
}

/// `Position[expr, pattern, levels, n]`: the positions of the parts that
/// match, `{i, j, …}`, with `0` for a head and `Key[k]` for an
/// association's value.
fn position(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let search = search!(system::Position, e, Levels::all, true, true);
    let pattern = check!(search.pattern(&ev.room()));
    let mut positions = Vec::new();
    search.run(ev, matching(&pattern), |(), at| {
        positions.push(levels::position(search.expr, at));
        true
    })?;
    Ok(Outcome::Value(Expr::normal(system::List, positions)))
}

/// `Count[expr, pattern, levels]`: how many parts match.
fn count_matches(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let search = search!(system::Count, e, Levels::arguments, false, false);
    let pattern = check!(search.pattern(&ev.room()));
    let mut n = 0;
    search.run(ev, matching(&pattern), |(), _| {
        n += 1;
        true
    })?;
    Ok(Outcome::Value(count(n)))
}

/// `FreeQ[expr, pattern, levels]`: whether no part matches.
fn free_q(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let search = search!(system::FreeQ, e, Levels::all, true, false);
    let pattern = check!(search.pattern(&ev.room()));
    Ok(truth(!any(ev, &search, &pattern)?))
}

/// `MemberQ[expr, pattern, levels]`: whether some part matches.
fn member_q(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let search = search!(system::MemberQ, e, Levels::arguments, false, false);
    let pattern = check!(search.pattern(&ev.room()));
    Ok(truth(any(ev, &search, &pattern)?))
}

/// Whether some part matches.
fn any(ev: &mut Evaluator<'_>, search: &Search<'_>, pattern: &Pattern) -> eval::Result<bool> {
    let mut found = false;
    search.run(ev, matching(pattern), |(), _| {
        found = true;
        false
    })?;
    Ok(found)
}

/// `DeleteCases[expr, pattern, levels, n]`: `expr` without the parts that
/// match (the first `n`), each tested as it is in `expr`; a deleted head
/// leaves its arguments as a `Sequence`. The whole expression is never
/// deleted.
fn delete_cases(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let search = search!(system::DeleteCases, e, Levels::arguments, false, true);
    let pattern = check!(search.pattern(&ev.room()));
    let mut positions: Vec<Vec<Step>> = Vec::new();
    search.run(ev, matching(&pattern), |(), at| {
        if !at.is_empty() {
            positions.push(at.to_vec());
        }
        true
    })?;
    positions.sort();
    let positions: Vec<&[Step]> = positions.iter().map(Vec::as_slice).collect();
    Ok(Outcome::Value(levels::delete(search.expr, &positions)))
}

#[cfg(test)]
mod tests;
