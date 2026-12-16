// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ordering: `Sort`, `OrderedQ` and `Order`, in the user order
//! ([`Expr::user_cmp`], RFC 0001), or by a function, as in Mathematica
//! (checked against Mathematica 15).
//!
//! `Sort[e]` sorts the arguments of any normal expression, keeping its
//! head (`Sort[f[c, a, b]]` is `f[a, b, c]`), and an association by its
//! values. `Sort[e, p]` takes `x` before `y` unless `p[x, y]` is `False` or
//! a negative number, as Mathematica does: it leaves `e` as it is when each
//! argument may come before the next, and otherwise merge sorts it, which
//! keeps arguments that `p` puts either way in their order
//! (`Sort[list, #1 <= #2 &]`), and puts the later one first when it puts
//! neither (`#1 < #2 &` on equal keys).

use core::cmp::Ordering;

use rtm_core::Attribute::Protected;
use rtm_core::{Expr, SymbolId, system};

use super::{Builtin, Outcome};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count, argument_range};

#[cfg(test)]
mod tests;

pub(super) const BUILTINS: &[Builtin] = &[
    builtin(system::Sort, sort),
    builtin(system::OrderedQ, ordered_q),
    builtin(system::Order, order),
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

/// `Order[a, b]`: 1 if `a` comes before `b`, -1 if after, 0 if they are
/// the same.
fn order(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [a, b] = e.args() else {
        return Ok(argument_count(system::Order, e.args().len(), 2).into());
    };
    let n = match a.user_cmp(b) {
        Ordering::Less => 1,
        Ordering::Equal => 0,
        Ordering::Greater => -1,
    };
    Ok(Outcome::Value(Expr::from(n)))
}

/// The parts of `e` to put in order: the arguments of a normal
/// expression, the values of an association; `None` for another atom.
enum Parts<'e> {
    Arguments(&'e Expr, &'e [Expr]),
    Rules(Vec<Expr>),
}

fn parts<'e>(f: SymbolId, call: &Expr, e: &'e Expr) -> Result<Parts<'e>, Failure> {
    if let Some(a) = e.as_association() {
        return Ok(Parts::Rules(a.rules().to_vec()));
    }
    match e.head() {
        Some(head) => Ok(Parts::Arguments(head, e.args())),
        None => Err(Failure::new(f, "normal", [Expr::from(1), call.clone()])),
    }
}

/// The value a part is sorted by: a rule's value for an association.
fn key(rule: &Expr) -> &Expr {
    rule.args().get(1).unwrap_or(rule)
}

/// Whether `x` may come before `y`: by the user order, or by `p[x, y]`.
fn before(ev: &mut Evaluator<'_>, p: Option<&Expr>, x: &Expr, y: &Expr) -> eval::Result<bool> {
    let Some(p) = p else {
        return Ok(x.user_cmp(y) != Ordering::Greater);
    };
    let value = ev.evaluate_nested(&Expr::normal(p.clone(), [x.clone(), y.clone()]))?;
    Ok(if value.is_symbol(system::False) {
        false
    } else if let Some(n) = value.as_number() {
        n.is_complex() || !n.is_negative()
    } else {
        true
    })
}

/// The arguments of `Sort` and `OrderedQ`: the expression and the
/// optional ordering function.
fn arguments(f: SymbolId, e: &Expr) -> Result<(&Expr, Option<&Expr>), Failure> {
    match e.args() {
        [x] => Ok((x, None)),
        [x, p] => Ok((x, Some(p))),
        args => Err(argument_range(f, args.len(), 1, 2)),
    }
}

/// `Sort[e]` and `Sort[e, p]`.
fn sort(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let (x, p) = match arguments(system::Sort, e) {
        Ok(arguments) => arguments,
        Err(failure) => return Ok(failure.into()),
    };
    let parts = match parts(system::Sort, e, x) {
        Ok(parts) => parts,
        Err(failure) => return Ok(failure.into()),
    };
    Ok(Outcome::Value(match parts {
        Parts::Arguments(head, args) => {
            let sorted = sorted(ev, p, args.to_vec(), |a| a)?;
            Expr::normal(head.clone(), sorted)
        }
        Parts::Rules(rules) => {
            let sorted = sorted(ev, p, rules, key)?;
            Expr::association(sorted).expect("the rules of an association")
        }
    }))
}

/// `items` in order by `key`: by the user order, stable; or as
/// Mathematica orders by a function.
fn sorted(
    ev: &mut Evaluator<'_>,
    p: Option<&Expr>,
    mut items: Vec<Expr>,
    key: fn(&Expr) -> &Expr,
) -> eval::Result<Vec<Expr>> {
    let Some(p) = p else {
        items.sort_by(|a, b| key(a).user_cmp(key(b)));
        return Ok(items);
    };
    if in_order(ev, Some(p), &items, key)? {
        return Ok(items);
    }
    merge_sort(ev, p, items, key)
}

/// Whether each item may come before the next.
fn in_order(
    ev: &mut Evaluator<'_>,
    p: Option<&Expr>,
    items: &[Expr],
    key: fn(&Expr) -> &Expr,
) -> eval::Result<bool> {
    for pair in items.windows(2) {
        if !before(ev, p, key(&pair[0]), key(&pair[1]))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A merge sort that takes the left item unless `p` says otherwise.
fn merge_sort(
    ev: &mut Evaluator<'_>,
    p: &Expr,
    mut items: Vec<Expr>,
    key: fn(&Expr) -> &Expr,
) -> eval::Result<Vec<Expr>> {
    if items.len() < 2 {
        return Ok(items);
    }
    let right = items.split_off(items.len() / 2);
    let left = merge_sort(ev, p, items, key)?;
    let right = merge_sort(ev, p, right, key)?;
    let mut merged = Vec::with_capacity(left.len() + right.len());
    let (mut left, mut right) = (left.into_iter().peekable(), right.into_iter().peekable());
    while let (Some(l), Some(r)) = (left.peek(), right.peek()) {
        let item = if before(ev, Some(p), key(l), key(r))? {
            left.next()
        } else {
            right.next()
        };
        merged.extend(item);
    }
    merged.extend(left);
    merged.extend(right);
    Ok(merged)
}

/// `OrderedQ[e]` and `OrderedQ[e, p]`.
fn ordered_q(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let (x, p) = match arguments(system::OrderedQ, e) {
        Ok(arguments) => arguments,
        Err(failure) => return Ok(failure.into()),
    };
    let ordered = match parts(system::OrderedQ, e, x) {
        Ok(Parts::Arguments(_, args)) => in_order(ev, p, args, |a| a)?,
        Ok(Parts::Rules(rules)) => in_order(ev, p, &rules, key)?,
        Err(failure) => return Ok(failure.into()),
    };
    let truth = if ordered { system::True } else { system::False };
    Ok(Outcome::Value(Expr::symbol(truth)))
}
