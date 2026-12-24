// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scoping constructs (RFC 0007, "Scoping and contexts"), as in
//! Mathematica 15: `With`.
//!
//! `With[{x = v, y := w, …}, body]` puts the values of its variables into
//! its held body, then evaluates it. The values given with `=` are
//! evaluated first, in turn, and those given with `:=` are not; each goes
//! in as it is, under `Hold` too, and a `Sequence` is not spliced. A
//! value is put in only where its variable is free, not inside a scoping
//! construct that has it as a local variable, and the variables of an
//! inner construct whose body has one free are renamed with a `$`
//! ([`substitute_scoped`]): `With[{x = y}, Hold[Function[y, x + y]]]` is
//! `Hold[Function[y$, y + y$]]`. Several lists of variables are nested
//! `With`s: `With[{x = 1}, {y = x}, body]` is `With[{x = 1}, With[{y = 1},
//! body]]`.
//!
//! A malformed list of variables is an error (RFC 0002, deviation 15),
//! where Mathematica leaves the `With` as it is.

use rtm_core::Attribute::{HoldAll, Protected};
use rtm_core::{Expr, SymbolId, system};
use rtm_pattern::substitute_scoped;

use super::{Builtin, MessageText, Outcome, error};
use crate::eval::{self, Evaluator, Stop};
use crate::failure::{Failure, argument_minimum};

pub(super) const BUILTINS: &[Builtin] = &[Builtin {
    symbol: system::With,
    attributes: &[HoldAll, Protected],
    messages: LOCAL_VARIABLES,
    function: Some(with),
    value: None,
}];

/// The messages of malformed lists of local variables, Mathematica's.
const LOCAL_VARIABLES: &[MessageText] = &[
    error("lvlist", "Local variable specification `1` is not a List."),
    error(
        "lvws",
        "Variable `1` in local variable specification `2` requires a value.",
    ),
    error(
        "lvset",
        "Local variable specification `1` contains `2`, which is an assignment to `3`; only assignments to symbols are allowed.",
    ),
    error(
        "dup",
        "Duplicate local variable `1` found in local variable specification `2`.",
    ),
];

/// `With[spec, body]`: the body with the values of the variables put in,
/// to be evaluated next.
fn with(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let args = e.args();
    let [spec, rest @ ..] = args else {
        return Ok(argument_minimum(system::With, 0, 2).into());
    };
    if rest.is_empty() {
        return Ok(argument_minimum(system::With, 1, 2).into());
    }
    let variables = match variables(system::With, spec) {
        Ok(variables) => variables,
        Err(failure) => return Ok(failure.into()),
    };
    let mut names = Vec::with_capacity(variables.len());
    let mut values = Vec::with_capacity(variables.len());
    for v in variables {
        names.push(v.name);
        values.push(if v.delayed {
            v.value.clone()
        } else {
            ev.evaluate_nested(v.value)?
        });
    }
    let body = match rest {
        [body] => body.clone(),
        _ => Expr::normal(system::With, rest.iter().cloned()),
    };
    let value =
        substitute_scoped(&body, &names, &values, &ev.room()).map_err(|_| Stop::StackLimit)?;
    Ok(Outcome::Value(value))
}

/// A local variable with its value: `x = v`, or `x := v` (`delayed`).
struct Variable<'a> {
    name: SymbolId,
    value: &'a Expr,
    delayed: bool,
}

/// The variables of `spec`, the list of local variables of a call of `f`,
/// each with a value, or the failure of a malformed one.
fn variables(f: SymbolId, spec: &Expr) -> Result<Vec<Variable<'_>>, Failure> {
    if !spec.has_head(system::List) {
        return Err(Failure::new(f, "lvlist", [spec.clone()]));
    }
    let mut variables: Vec<Variable<'_>> = Vec::with_capacity(spec.args().len());
    for v in spec.args() {
        let delayed = v.has_head(system::SetDelayed);
        let [lhs, value] = v.args() else {
            return Err(Failure::new(f, "lvws", [v.clone(), spec.clone()]));
        };
        if !(delayed || v.has_head(system::Set)) {
            return Err(Failure::new(f, "lvws", [v.clone(), spec.clone()]));
        }
        let Some(name) = lhs.as_symbol() else {
            let params = [spec.clone(), v.clone(), lhs.clone()];
            return Err(Failure::new(f, "lvset", params));
        };
        if variables.iter().any(|w| w.name == name) {
            return Err(Failure::new(f, "dup", [lhs.clone(), spec.clone()]));
        }
        variables.push(Variable {
            name,
            value,
            delayed,
        });
    }
    Ok(variables)
}

#[cfg(test)]
mod tests;
