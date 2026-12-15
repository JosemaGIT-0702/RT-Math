// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A symbol's definitions as lists of rules: `OwnValues`, `DownValues`,
//! `UpValues`, `SubValues`, `DefaultValues` and `Messages`; and `Default`
//! (RFC 0007, "Definitions").
//!
//! Each gives `HoldPattern[lhs] :> rhs` for each rule, as it was written,
//! the rules without patterns first, then the others in the order they
//! are tried. Assigning one (`DownValues[f] = {…}`, in `assignment`)
//! replaces the rules, kept in the order given.

use rtm_core::Attribute::{HoldAll, Protected};
use rtm_core::{Expr, ExprKind, SymbolId, system};

use super::{Builtin, MessageText, Outcome, error};
use crate::definitions::Place;
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count, count};

const VALUES: &[MessageText] = &[
    error(
        "sym",
        "Argument `1` at position `2` is expected to be a symbol or the name of an existing symbol.",
    ),
    error(
        "vlist",
        "Cannot set `1` to `2`; value must be a list of rules.",
    ),
];

/// The functions and the places they list.
const FUNCTIONS: [(SymbolId, Place); 6] = [
    (system::OwnValues, Place::Own),
    (system::DownValues, Place::Down),
    (system::UpValues, Place::Up),
    (system::SubValues, Place::Sub),
    (system::DefaultValues, Place::Default),
    (system::Messages, Place::Message),
];

/// The built-in defaults, Mathematica's: `Default[Plus]` is 0,
/// `Default[Times]` 1 and `Default[Power, 2]` 1.
pub(crate) const DEFAULTS: &[(SymbolId, Option<i64>, i64)] = &[
    (system::Plus, None, 0),
    (system::Times, None, 1),
    (system::Power, Some(2), 1),
];

pub(super) const BUILTINS: &[Builtin] = &[
    values(system::OwnValues, |ev, e| list(ev, e, Place::Own)),
    values(system::DownValues, |ev, e| list(ev, e, Place::Down)),
    values(system::UpValues, |ev, e| list(ev, e, Place::Up)),
    values(system::SubValues, |ev, e| list(ev, e, Place::Sub)),
    values(system::DefaultValues, |ev, e| list(ev, e, Place::Default)),
    values(system::Messages, |ev, e| list(ev, e, Place::Message)),
    Builtin {
        symbol: system::Default,
        attributes: &[Protected],
        messages: &[],
        function: Some(default),
        value: None,
    },
];

const fn values(symbol: SymbolId, function: super::Function) -> Builtin {
    Builtin {
        symbol,
        attributes: &[HoldAll, Protected],
        messages: VALUES,
        function: Some(function),
        value: None,
    }
}

/// The place the function `f` lists, if it is one of them.
pub(super) fn place(f: SymbolId) -> Option<Place> {
    FUNCTIONS.iter().find(|&&(g, _)| g == f).map(|&(_, p)| p)
}

/// The function that lists `place`.
pub(super) fn function(place: Place) -> SymbolId {
    FUNCTIONS
        .iter()
        .find(|&&(_, p)| p == place)
        .map(|&(f, _)| f)
        .expect("every place has a function")
}

/// `DownValues[f]` and the like: the rules of `f` at `place`. `f` may
/// also be a symbol's name.
fn list(ev: &mut Evaluator<'_>, e: &Expr, place: Place) -> eval::Result<Outcome> {
    let f = function(place);
    let [arg] = e.args() else {
        return Ok(argument_count(f, e.args().len(), 1).into());
    };
    let id = match arg.kind() {
        ExprKind::Symbol(id) => Some(id),
        ExprKind::String(name) => ev.session.contexts.resolve(name).ok(),
        _ => None,
    };
    let Some(id) = id else {
        return Ok(Failure::new(f, "sym", [arg.clone(), count(1)]).into());
    };
    let rules = ev.session.symbols.rules(id, place);
    let shown = rules.iter().flat_map(|r| r.iter()).map(|r| r.shown());
    Ok(Outcome::Value(Expr::normal(system::List, shown)))
}

/// `Default[f]`, `Default[f, i]`, `Default[f, i, n]`: the value of a
/// missing optional argument, as `f`'s defaults give it; otherwise it
/// stays as it is.
fn default(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let rules = e
        .args()
        .first()
        .and_then(Expr::as_symbol)
        .and_then(|f| ev.session.symbols.rules(f, Place::Default));
    let value = match rules {
        Some(rules) => ev.apply_rules(&rules, e)?,
        None => None,
    };
    Ok(value.map_or(Outcome::Unevaluated, Outcome::Value))
}

#[cfg(test)]
mod tests;
