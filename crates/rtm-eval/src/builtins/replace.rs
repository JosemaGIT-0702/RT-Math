// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replacement: `ReplaceAll` (`/.`), `Replace`, `ReplaceRepeated` (`//.`)
//! and `ReplaceList` (RFC 0007, "Pattern matching").
//!
//! As in Mathematica, the rules are a rule, a list of rules, an
//! association (its rules), or a list of such lists, which gives a list of
//! results. Each part is given the first rule that matches it, in the
//! order written; `lhs :> rhs /; test` holds only when `test` does (with
//! `->`, `/; test` is part of the right side). A rule's right side goes
//! in unevaluated: the result is evaluated as usual, so inside `Hold`
//! nothing is. The one-argument operator forms (`ReplaceAll[rules]`) stay
//! as they are, for now.

use std::ops::ControlFlow::{Break, Continue};

use rtm_core::Attribute::Protected;
use rtm_core::{Expr, ExprKind, SymbolId, system};

use super::options::{is_option, limit, options};
use super::{Builtin, MessageText, Outcome, error, warning};
use crate::definitions::Rule;
use crate::eval::{self, Evaluator, Stop};
use crate::failure::{Failure, argument_range, count, pattern_failure};
use crate::levels::Levels;

const NOT_RULES: MessageText = error(
    "reps",
    "`1` is neither a list of replacement rules nor a valid dispatch table and so cannot be used for replacing.",
);

const MIXED: MessageText = error(
    "rmix",
    "Elements of `1` are a mixture of lists and nonlists.",
);

const REPS: &[MessageText] = &[NOT_RULES, MIXED];

const REPEATED: &[MessageText] = &[
    NOT_RULES,
    MIXED,
    warning("rrlim", "Exiting after `1` scanned `2` times."),
];

pub(super) const BUILTINS: &[Builtin] = &[
    builtin(system::ReplaceAll, REPS, replace_all),
    builtin(system::Replace, REPS, replace),
    builtin(system::ReplaceRepeated, REPEATED, replace_repeated),
    builtin(system::ReplaceList, REPS, replace_list),
];

const fn builtin(
    symbol: SymbolId,
    messages: &'static [MessageText],
    function: super::Function,
) -> Builtin {
    Builtin {
        symbol,
        attributes: &[Protected],
        messages,
        function: Some(function),
        value: None,
    }
}

/// The default of `ReplaceRepeated`'s `MaxIterations`, Mathematica's.
const MAX_ITERATIONS: u64 = 65536;

/// Rules, as a replacement function takes them.
enum Replacements {
    /// One list of rules: one result.
    One(Vec<Rule>),
    /// A list of lists of rules: a list of results.
    Many(Vec<Vec<Rule>>),
}

impl Replacements {
    /// The rules `e` gives to `f`; `room` is the evaluator's stack check.
    fn new(f: SymbolId, e: &Expr, room: &dyn Fn() -> bool) -> Result<Replacements, Failure> {
        let reps = || {
            let shown = if e.has_head(system::List) {
                e.clone()
            } else {
                Expr::normal(system::List, [e.clone()])
            };
            Failure::new(f, "reps", [shown])
        };
        if !e.has_head(system::List) {
            return Ok(Replacements::One(rules(e, room).ok_or_else(reps)??));
        }
        let lists = e.args().iter().filter(|x| x.has_head(system::List)).count();
        if lists == 0 {
            return Ok(Replacements::One(rules(e, room).ok_or_else(reps)??));
        }
        if lists < e.args().len() {
            return Err(Failure::new(f, "rmix", [e.clone()]));
        }
        let mut many = Vec::new();
        for list in e.args() {
            let reps = || Failure::new(f, "reps", [list.clone()]);
            many.push(rules(list, room).ok_or_else(reps)??);
        }
        Ok(Replacements::Many(many))
    }

    /// The result of `each` for each list: one, or a list of them.
    fn each(
        &self,
        mut each: impl FnMut(&[Rule]) -> eval::Result<Result<Expr, Failure>>,
    ) -> eval::Result<Outcome> {
        let lists: &[Vec<Rule>] = match self {
            Replacements::One(rules) => core::slice::from_ref(rules),
            Replacements::Many(lists) => lists,
        };
        let mut results = Vec::with_capacity(lists.len());
        for rules in lists {
            match each(rules)? {
                Ok(result) => results.push(result),
                Err(failure) => return Ok(failure.into()),
            }
        }
        Ok(Outcome::Value(match self {
            Replacements::One(_) => results.pop().expect("one result"),
            Replacements::Many(_) => Expr::normal(system::List, results),
        }))
    }
}

/// The rules of a rule, a list of rules or an association; `None` when it
/// is none of these, a failure when a left side is malformed.
fn rules(e: &Expr, room: &dyn Fn() -> bool) -> Option<Result<Vec<Rule>, Failure>> {
    let items: Vec<&Expr> = if let Some(association) = e.as_association() {
        association.rules().iter().collect()
    } else if e.has_head(system::List) {
        e.args().iter().collect()
    } else {
        vec![e]
    };
    let mut rules = Vec::with_capacity(items.len());
    for item in items {
        match rule(item, room)? {
            Ok(rule) => rules.push(rule),
            Err(failure) => return Some(Err(failure)),
        }
    }
    Some(Ok(rules))
}

/// The rule `e` is, `lhs -> rhs` or `lhs :> rhs` (with `:> rhs /; test` a
/// condition); `None` when it is not a rule, a failure when its left side
/// is malformed or too deep for the stack (`room`).
pub(super) fn rule(e: &Expr, room: &dyn Fn() -> bool) -> Option<Result<Rule, Failure>> {
    let [lhs, rhs] = e.args() else {
        return None;
    };
    let rule = if e.has_head(system::Rule) {
        Rule::new(lhs, rhs, room)
    } else if e.has_head(system::RuleDelayed) {
        match rhs.args() {
            [value, test] if rhs.has_head(system::Condition) => {
                Rule::conditional(lhs.clone(), value, test, room)
            }
            _ => Rule::new(lhs, rhs, room),
        }
    } else {
        return None;
    };
    Some(rule.map_err(|error| pattern_failure(&error)))
}

/// The result of the first of `rules` that matches `e`, if any. When the
/// head of `e` is among `flat` (see [`flat_heads`]), as `ReplaceAll` and
/// `ReplaceRepeated` have it, a rule can match part of `e`, after the
/// whole and before the next rule: `fl[a, b, c] /. fl[a, b] -> x` gives
/// `fl[x, c]`.
fn first(
    ev: &mut Evaluator<'_>,
    rules: &[Rule],
    e: &Expr,
    flat: &[SymbolId],
) -> eval::Result<Option<Expr>> {
    let parts = !flat.is_empty()
        && e.head()
            .and_then(Expr::as_symbol)
            .is_some_and(|h| flat.contains(&h));
    for rule in rules {
        if let Some(key) = rule.pattern.literal() {
            if key == e {
                return Ok(Some(rule.rhs.expr().clone()));
            }
        } else if let Some(value) = ev.apply_rule(rule, e)? {
            return Ok(Some(value));
        }
        if parts && let Some(value) = ev.apply_part(rule, e)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// `expr /. rules`: each part of `expr`, from the whole down, heads
/// included, replaced by the first rule that matches it; the parts of a
/// replaced part are left as they are. Of an association, the values are
/// parts, not the keys.
fn replace_all(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [x, rules] = e.args() else {
        return Ok(match e.args().len() {
            1 => Outcome::Unevaluated,
            n => argument_range(system::ReplaceAll, n, 1, 2).into(),
        });
    };
    let replacements = match Replacements::new(system::ReplaceAll, rules, &ev.room()) {
        Ok(r) => r,
        Err(failure) => return Ok(failure.into()),
    };
    replacements.each(|rules| {
        let flat = flat_heads(ev, rules);
        Ok(Ok(
            everywhere(ev, rules, &flat, x)?.unwrap_or_else(|| x.clone())
        ))
    })
}

/// The heads of `rules` whose calls they can match part of (see
/// [`Pattern::part_head`](rtm_pattern::Pattern::part_head)) and that are
/// `Flat`: looked up once for a pass of [`everywhere`], usually none.
fn flat_heads(ev: &Evaluator<'_>, rules: &[Rule]) -> Vec<SymbolId> {
    let mut heads: Vec<SymbolId> = Vec::new();
    for head in rules.iter().filter_map(|rule| rule.pattern.part_head()) {
        if !heads.contains(&head) && ev.is_flat(head) {
            heads.push(head);
        }
    }
    heads
}

/// `e` with [`replace_all`]'s replacements; `None` when none applied.
/// `flat` is [`flat_heads`] of `rules`.
fn everywhere(
    ev: &mut Evaluator<'_>,
    rules: &[Rule],
    flat: &[SymbolId],
    e: &Expr,
) -> eval::Result<Option<Expr>> {
    ev.check_stack()?;
    if let Some(value) = first(ev, rules, e, flat)? {
        return Ok(Some(value));
    }
    match e.kind() {
        ExprKind::Normal { head, args } => {
            let new_head = everywhere(ev, rules, flat, head)?;
            let mut new_args: Option<Vec<Expr>> = None;
            for (i, arg) in args.iter().enumerate() {
                if let Some(new) = everywhere(ev, rules, flat, arg)? {
                    new_args.get_or_insert_with(|| args.to_vec())[i] = new;
                }
            }
            if new_head.is_none() && new_args.is_none() {
                return Ok(None);
            }
            let head = new_head.unwrap_or_else(|| head.clone());
            Ok(Some(Expr::normal(
                head,
                new_args.unwrap_or_else(|| args.to_vec()),
            )))
        }
        ExprKind::Association(association) => {
            let mut new_rules: Option<Vec<Expr>> = None;
            for (i, rule) in association.rules().iter().enumerate() {
                let [key, value] = rule.args() else { continue };
                if let Some(new) = everywhere(ev, rules, flat, value)? {
                    let head = rule.head().expect("a rule").clone();
                    new_rules.get_or_insert_with(|| association.rules().to_vec())[i] =
                        Expr::normal(head, [key.clone(), new]);
                }
            }
            Ok(new_rules.map(|r| Expr::association(r).expect("rules")))
        }
        _ => Ok(None),
    }
}

/// `Replace[expr, rules]`: `expr` replaced by the first rule that matches
/// it. `Replace[expr, rules, levels]` replaces the parts at `levels`
/// instead, the deepest first, each with its own parts already replaced;
/// with `Heads -> True`, heads are parts.
fn replace(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let f = system::Replace;
    let args = e.args();
    if args.len() < 2 {
        return Ok(match args.len() {
            1 => Outcome::Unevaluated,
            n => argument_range(f, n, 1, 2).into(),
        });
    }
    let (x, rules) = (&args[0], &args[1]);
    let (spec, given) = match args.get(2) {
        Some(spec) if !is_option(spec) => (Some(spec), &args[3..]),
        _ => (None, &args[2..]),
    };
    let after = if spec.is_some() { 3 } else { 2 };
    let [heads] = match options(f, e, given, after, [system::Heads]) {
        Ok(values) => values,
        Err(failure) => return Ok(failure.into()),
    };
    let heads = match heads {
        None => false,
        Some(v) if v.is_symbol(system::True) => true,
        Some(v) if v.is_symbol(system::False) => false,
        Some(v) => {
            let failure = Failure::new(f, "opttf", [Expr::symbol(system::Heads), v]);
            return Ok(failure.into());
        }
    };
    let levels = match spec {
        None => Levels::WHOLE,
        Some(spec) => match Levels::new(spec, heads) {
            Some(levels) => levels,
            None => return Ok(Failure::new(f, "level", [spec.clone()]).into()),
        },
    };
    let replacements = match Replacements::new(f, rules, &ev.room()) {
        Ok(r) => r,
        Err(failure) => return Ok(failure.into()),
    };
    replacements.each(|rules| {
        let guard = ev.stack_guard();
        let mut replace = |part: &Expr| {
            ev.check_abort()?;
            first(ev, rules, part, &[])
        };
        let new = levels.map(x, &guard, &mut replace)?;
        Ok(Ok(new.unwrap_or_else(|| x.clone())))
    })
}

/// `expr //. rules`: `expr /. rules`, evaluated, again and again until it
/// no longer changes, at most `MaxIterations` (65536) times; then, as in
/// Mathematica, the last result, with the warning `rrlim`.
fn replace_repeated(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let f = system::ReplaceRepeated;
    let args = e.args();
    if args.len() < 2 {
        return Ok(match args.len() {
            1 => Outcome::Unevaluated,
            n => argument_range(f, n, 1, 2).into(),
        });
    }
    let (x, rules) = (&args[0], &args[1]);
    let [max] = match options(f, e, &args[2..], 2, [system::MaxIterations]) {
        Ok(values) => values,
        Err(failure) => return Ok(failure.into()),
    };
    let max = match max {
        None => MAX_ITERATIONS,
        Some(v) => match limit(&v) {
            Some(n) => n,
            None => {
                let failure = Failure::new(f, "iopnf", [Expr::symbol(system::MaxIterations), v]);
                return Ok(failure.into());
            }
        },
    };
    let replacements = match Replacements::new(f, rules, &ev.room()) {
        Ok(r) => r,
        Err(failure) => return Ok(failure.into()),
    };
    replacements.each(|rules| {
        let mut current = x.clone();
        let mut done = 0;
        while done < max {
            ev.check_abort()?;
            // Evaluation in between can change attributes.
            let flat = flat_heads(ev, rules);
            let Some(new) = everywhere(ev, rules, &flat, &current)? else {
                return Ok(Ok(current));
            };
            let new = ev.evaluate_nested(&new)?;
            if new == current {
                return Ok(Ok(current));
            }
            current = new;
            done += 1;
        }
        let shown = Expr::number(rtm_num::Integer::from(max));
        ev.warn(Failure::new(f, "rrlim", [x.clone(), shown]), e);
        Ok(Ok(current))
    })
}

/// `ReplaceList[expr, rules]`: the results of every rule that matches
/// `expr`, each in every way it matches, in order; `ReplaceList[expr,
/// rules, n]` at most `n` of them.
fn replace_list(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let f = system::ReplaceList;
    let (x, rules, n) = match e.args() {
        [_] => return Ok(Outcome::Unevaluated),
        [x, rules] => (x, rules, u64::MAX),
        [x, rules, n] => match limit(n) {
            Some(n) => (x, rules, n),
            None => return Ok(Failure::new(f, "innf", [e.clone(), count(3)]).into()),
        },
        args => return Ok(argument_range(f, args.len(), 2, 3).into()),
    };
    let replacements = match Replacements::new(f, rules, &ev.room()) {
        Ok(r) => r,
        Err(failure) => return Ok(failure.into()),
    };
    replacements.each(|rules| {
        let mut results = Vec::new();
        for rule in rules {
            if results.len() as u64 >= n {
                break;
            }
            if let Some(key) = rule.pattern.literal() {
                if key == x {
                    results.push(rule.rhs.expr().clone());
                }
                continue;
            }
            let room = ev.room();
            let mut deep = false;
            let full = ev.for_each_match(&rule.pattern, x, |b| {
                let Some(result) = rule.rhs.instantiate_guarded(b, &room) else {
                    deep = true;
                    return Break(());
                };
                results.push(result);
                if results.len() as u64 >= n {
                    Break(())
                } else {
                    Continue(())
                }
            })?;
            if deep {
                return Err(Stop::StackLimit);
            }
            if full.is_break() {
                break;
            }
        }
        Ok(Ok(Expr::normal(system::List, results)))
    })
}

#[cfg(test)]
mod tests;
