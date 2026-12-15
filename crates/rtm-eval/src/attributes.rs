// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the attributes of its head reshape a call, once its arguments are
//! evaluated (RFC 0007, "The evaluation sequence", steps 5 and 6). As in
//! Mathematica, they work on held arguments too, and not at all under
//! `HoldAllComplete`:
//!
//! - `Flat`: nested calls of the same head are flattened, at any depth:
//!   `f[a, f[b, f[c]]]` is `f[a, b, c]`.
//! - `Listable`: a call with lists among its arguments is threaded over
//!   them, `f[{a, b}, c]` being `{f[a, c], f[b, c]}`; lists of different
//!   lengths are an error (`Thread::tdlen`). Without lists, it is threaded
//!   over associations with the same keys in the same order,
//!   `f[<|k -> 1|>]` being `<|k -> f[1]|>` (`Association::incmp` if the
//!   keys differ).
//! - `Orderless`: the arguments are sorted into the canonical order (RFC
//!   0001).
//! - `NumericFunction`: a `Failure` among the arguments is the call's value;
//!   several distinct ones combine into `Failure["Multiple", <|"Failures"
//!   -> {…}|>]` (RFC 0002, deviation 4).

use rtm_core::{Attribute, Attributes, Expr, ExprKind, SymbolId, system};

use crate::builtins::{MessageText, error};
use crate::failure::Failure;

/// The messages issued here, by symbol.
pub(crate) const MESSAGES: &[(SymbolId, &[MessageText])] = &[
    (
        system::Thread,
        &[error(
            "tdlen",
            "Objects of unequal length in `1` cannot be combined.",
        )],
    ),
    (
        system::Association,
        &[error(
            "incmp",
            "The arguments `1` and `2` in `3` are incompatible.",
        )],
    ),
];

/// What the attributes make of a call.
#[derive(Debug)]
pub(crate) enum Reshaped {
    /// The call, reshaped or not, for its rules.
    Call(Expr),
    /// Its value, to be evaluated again: threaded, or a failure among its
    /// arguments.
    Value(Expr),
    /// It cannot be threaded: the failure, and the call.
    Failed(Failure, Expr),
}

/// `e`, a call whose head has `attributes`, reshaped by them.
pub(crate) fn reshape(e: Expr, attributes: Attributes) -> Reshaped {
    if attributes.contains(Attribute::HoldAllComplete) {
        return Reshaped::Call(e);
    }
    let mut e = e;
    if attributes.contains(Attribute::Flat) {
        e = flattened(e);
    }
    if attributes.contains(Attribute::Listable) {
        match threaded(&e) {
            Ok(Some(value)) => return Reshaped::Value(value),
            Ok(None) => {}
            Err(failure) => return Reshaped::Failed(failure, e),
        }
    }
    if attributes.contains(Attribute::Orderless) {
        e = sorted(e);
    }
    if attributes.contains(Attribute::NumericFunction)
        && let Some(failure) = failures(&e)
    {
        return Reshaped::Value(failure);
    }
    Reshaped::Call(e)
}

/// `e` with nested calls of its head flattened into it.
fn flattened(e: Expr) -> Expr {
    let head = e.head().expect("a call");
    if !e.args().iter().any(|a| a.head() == Some(head)) {
        return e;
    }
    let mut args = Vec::with_capacity(e.args().len() + 2);
    flatten_into(&e, head, &mut args);
    Expr::normal(head.clone(), args)
}

fn flatten_into(e: &Expr, head: &Expr, out: &mut Vec<Expr>) {
    for a in e.args() {
        if a.head() == Some(head) {
            flatten_into(a, head, out);
        } else {
            out.push(a.clone());
        }
    }
}

/// `e` threaded over its lists, or else its associations; `None` if it has
/// neither.
fn threaded(e: &Expr) -> Result<Option<Expr>, Failure> {
    let head = e.head().expect("a call");
    let args = e.args();
    // Over lists.
    let mut length = None;
    for a in args.iter().filter(|a| a.has_head(system::List)) {
        match length {
            None => length = Some(a.args().len()),
            Some(n) if n != a.args().len() => {
                return Err(Failure::new(system::Thread, "tdlen", [e.clone()]));
            }
            Some(_) => {}
        }
    }
    if let Some(n) = length {
        let calls = (0..n).map(|i| {
            let args = args.iter().map(|a| {
                if a.has_head(system::List) {
                    a.args()[i].clone()
                } else {
                    a.clone()
                }
            });
            Expr::normal(head.clone(), args)
        });
        return Ok(Some(Expr::normal(system::List, calls)));
    }
    // Over associations.
    let mut first: Option<&Expr> = None;
    for a in args {
        let Some(assoc) = a.as_association() else {
            continue;
        };
        match first {
            None => first = Some(a),
            Some(f) => {
                let keys = |x: &rtm_core::Association| {
                    x.rules()
                        .iter()
                        .map(|r| r.args()[0].clone())
                        .collect::<Vec<_>>()
                };
                if keys(f.as_association().expect("an association")) != keys(assoc) {
                    let params = [f.clone(), a.clone(), e.clone()];
                    return Err(Failure::new(system::Association, "incmp", params));
                }
            }
        }
    }
    let Some(first) = first.and_then(Expr::as_association) else {
        return Ok(None);
    };
    let rules = first.rules().iter().enumerate().map(|(i, rule)| {
        let args = args.iter().map(|a| match a.as_association() {
            Some(assoc) => assoc.rules()[i].args()[1].clone(),
            None => a.clone(),
        });
        let value = Expr::normal(head.clone(), args);
        Expr::normal(
            rule.head().expect("a rule").clone(),
            [rule.args()[0].clone(), value],
        )
    });
    // A call of Association, not the atom: making it evaluates the
    // values, as in Mathematica (`<|k -> {1, 2}|>` gives
    // `<|k -> {f[1], f[2]}|>`).
    Ok(Some(Expr::normal(system::Association, rules)))
}

/// `e` with its arguments in the canonical order.
pub(crate) fn sorted(e: Expr) -> Expr {
    if e.args().is_sorted() {
        return e;
    }
    let mut args = e.args().to_vec();
    args.sort();
    Expr::normal(e.head().expect("a call").clone(), args)
}

/// The failure among the arguments of `e`, or the failures combined, if
/// it has any.
fn failures(e: &Expr) -> Option<Expr> {
    if !e.args().iter().any(is_failure) {
        return None;
    }
    let mut all: Vec<Expr> = Vec::new();
    for a in e.args().iter().filter(|a| is_failure(a)) {
        let multiple = multiple(a);
        for f in multiple.unwrap_or(core::slice::from_ref(a)) {
            if !all.contains(f) {
                all.push(f.clone());
            }
        }
    }
    if let [one] = all.as_slice() {
        return Some(one.clone());
    }
    let list = Expr::normal(system::List, all);
    let rule = Expr::normal(system::Rule, [Expr::string("Failures"), list]);
    let details = Expr::association([rule]).expect("a rule");
    Some(Expr::normal(
        system::Failure,
        [Expr::string("Multiple"), details],
    ))
}

/// Whether `e` is a `Failure`.
fn is_failure(e: &Expr) -> bool {
    e.has_head(system::Failure)
}

/// The failures a `Failure["Multiple", …]` lists.
fn multiple(e: &Expr) -> Option<&[Expr]> {
    let [tag, details] = e.args() else {
        return None;
    };
    if tag.as_str() != Some("Multiple") {
        return None;
    }
    let ExprKind::Association(details) = details.kind() else {
        return None;
    };
    let list = details.get(&Expr::string("Failures"))?.args().get(1)?;
    list.has_head(system::List).then(|| list.args())
}

#[cfg(test)]
mod tests;
