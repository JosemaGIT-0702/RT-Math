// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Attributes`, `SetAttributes` and `ClearAttributes`.
//!
//! As in Mathematica, `Protected` does not stop a change of attributes;
//! `Locked` does. A call with any error changes nothing: Mathematica gives
//! the attributes to the valid symbols of `SetAttributes[{f, 1}, a]`, RT-Math
//! to none, since the call is a `Failure`.

use rtm_core::Attribute::{HoldAll, HoldFirst, Listable, Locked, Protected};
use rtm_core::{Attribute, Attributes, Expr, ExprKind, SymbolId, system};

use super::{Builtin, Outcome, error};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count};

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Attributes,
        attributes: &[HoldAll, Listable, Protected],
        messages: &[error("attnf", "`1` is not a known attribute.")],
        function: Some(attributes),
        value: None,
    },
    Builtin {
        symbol: system::SetAttributes,
        attributes: &[HoldFirst, Protected],
        messages: &[],
        function: Some(set_attributes),
        value: None,
    },
    Builtin {
        symbol: system::ClearAttributes,
        attributes: &[HoldFirst, Protected],
        messages: &[],
        function: Some(clear_attributes),
        value: None,
    },
];

/// `Attributes[f]`: the attributes of the symbol `f`, or of the symbol a
/// string names, in alphabetical order.
fn attributes(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [arg] = e.args() else {
        return Ok(argument_count(system::Attributes, e.args().len(), 1).into());
    };
    let Some(id) = symbol_or_string(ev, arg) else {
        let failure = Failure::new(system::Attributes, "ssle", [e.clone(), Expr::from(1)]);
        return Ok(failure.into());
    };
    let mut attributes = ev.session.symbols.attributes(id);
    // `Temporary` mirrors the creation flag, the same in every session
    // (RFC 0001).
    if id.is_temporary() {
        attributes.insert(Attribute::Temporary);
    }
    let list = attributes.iter().map(|a| Expr::symbol(a.symbol()));
    Ok(Outcome::Value(Expr::normal(system::List, list)))
}

/// `SetAttributes[f, attr]` or `SetAttributes[{f, g}, {attr, …}]`.
fn set_attributes(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    change(ev, e, system::SetAttributes)
}

/// `ClearAttributes[f, attr]` or `ClearAttributes[{f, g}, {attr, …}]`. As
/// in Mathematica, a name that is not an attribute is ignored.
fn clear_attributes(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    change(ev, e, system::ClearAttributes)
}

/// `SetAttributes` or `ClearAttributes`, as `f` says.
fn change(ev: &mut Evaluator<'_>, e: &Expr, f: SymbolId) -> eval::Result<Outcome> {
    let [symbols, attributes] = e.args() else {
        return Ok(argument_count(f, e.args().len(), 2).into());
    };
    let set = f == system::SetAttributes;
    // Everything is checked before anything changes.
    let mut ids = Vec::new();
    for s in list(symbols) {
        match symbol_or_string(ev, s) {
            Some(id) => ids.push(id),
            None => return Ok(Failure::new(f, "sym", [s.clone(), Expr::from(1)]).into()),
        }
    }
    let mut change = Attributes::EMPTY;
    for a in list(attributes) {
        let Some(id) = a.as_symbol() else {
            return Ok(Failure::new(f, "sym", [a.clone(), Expr::from(2)]).into());
        };
        match Attribute::from_symbol(id) {
            Some(attribute) => change.insert(attribute),
            None if set => {
                let failure = Failure::new(system::Attributes, "attnf", [a.clone()]);
                return Ok(failure.into());
            }
            None => {}
        }
    }
    for &id in &ids {
        if ev.session.symbols.attributes(id).contains(Locked) {
            let failure = Failure::new(system::Attributes, "locked", [Expr::symbol(id)]);
            return Ok(failure.into());
        }
    }
    for id in ids {
        let mut attributes = ev.session.symbols.attributes(id);
        for attribute in change.iter() {
            if set {
                attributes.insert(attribute);
            } else {
                attributes.remove(attribute);
            }
        }
        ev.session.set_attributes(id, attributes);
    }
    Ok(Outcome::Value(Expr::symbol(system::Null)))
}

/// The elements of `e` if it is a list, else `e` alone.
fn list(e: &Expr) -> &[Expr] {
    if e.has_head(system::List) {
        e.args()
    } else {
        core::slice::from_ref(e)
    }
}

/// The symbol `e` is, or the one the string `e` names in the session's
/// contexts.
fn symbol_or_string(ev: &Evaluator<'_>, e: &Expr) -> Option<SymbolId> {
    match e.kind() {
        ExprKind::Symbol(id) => Some(id),
        ExprKind::String(name) => ev.session.contexts.resolve(name).ok(),
        _ => None,
    }
}
