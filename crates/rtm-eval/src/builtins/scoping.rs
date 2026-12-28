// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scoping constructs (RFC 0007, "Scoping and contexts"), as in
//! Mathematica 15: `With`, `Module` and `Block`.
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
//! `Module[{x, y = v, z := w, …}, body]` puts new temporary symbols in
//! place of its variables the same way, then evaluates the body. The
//! symbols are named after the variables and numbered by `$ModuleNumber`
//! (``x$12`` in `x`'s context), one number for each `Module` evaluated,
//! skipping the numbers whose names exist already. A variable given a
//! value has it as its symbol's own value: given with `=`, evaluated
//! before the symbols are made; with `:=`, as it is. The symbols are
//! `Temporary`.
//!
//! `Block[{x, y = v, z := w, …}, body]` evaluates its body with the
//! variables themselves cleared, without attributes or definitions, and
//! given their values, then gives them back what they had and evaluates
//! the body's value again. The values given with `=` are evaluated first,
//! with the outer variables in view. A session setting such as
//! `$RecursionLimit` or `$Context` is set back to its default instead,
//! then to its value.
//! The built-in code of a symbol stays.
//!
//! A malformed list of variables is an error (RFC 0002, deviation 15),
//! where Mathematica leaves the construct as it is.

use rtm_core::Attribute::{HoldAll, Locked, Protected};
use rtm_core::{EvalStamp, Expr, SymbolId, system};
use rtm_pattern::substitute_scoped;

use super::assignment::Setting;
use super::{Builtin, MessageText, Outcome, error};
use crate::definitions::{Place, Rule};
use crate::eval::{self, Evaluator, Stop};
use crate::failure::{Failure, argument_count, argument_minimum};

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::With,
        attributes: &[HoldAll, Protected],
        messages: &[LVLIST, LVWS, LVSET, DUP],
        function: Some(with),
        value: None,
    },
    Builtin {
        symbol: system::Module,
        attributes: &[HoldAll, Protected],
        messages: &[LVLIST, LVSYM, LVSET, DUP],
        function: Some(module),
        value: None,
    },
    Builtin {
        symbol: system::Block,
        attributes: &[HoldAll, Protected],
        messages: &[LVLIST, LVSYM, LVSET, DUP, LOCKV, LOCKT],
        function: Some(block),
        value: None,
    },
];

// The messages of malformed lists of local variables, Mathematica's.
const LVLIST: MessageText = error("lvlist", "Local variable specification `1` is not a List.");
const LVWS: MessageText = error(
    "lvws",
    "Variable `1` in local variable specification `2` requires a value.",
);
const LVSYM: MessageText = error(
    "lvsym",
    "Local variable specification `1` contains `2`, which is not a symbol or an assignment to a symbol.",
);
const LVSET: MessageText = error(
    "lvset",
    "Local variable specification `1` contains `2`, which is an assignment to `3`; only assignments to symbols are allowed.",
);
const DUP: MessageText = error(
    "dup",
    "Duplicate local variable `1` found in local variable specification `2`.",
);
const LOCKV: MessageText = error(
    "lockv",
    "Cannot localize locked symbol `1` in local variable specification `2`.",
);
const LOCKT: MessageText = error(
    "lockt",
    "Cannot localize locked symbol `1` in assignment `2` from local variable specification `3`.",
);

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
    let names: Vec<SymbolId> = variables.iter().map(|v| v.name).collect();
    let mut values = Vec::with_capacity(variables.len());
    for v in &variables {
        values.push(match v.value {
            Some(Value::Delayed(value)) => value.clone(),
            Some(Value::Now(value)) => ev.evaluate_nested(value)?,
            None => unreachable!("a variable of `With` has a value"),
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

/// `Module[spec, body]`: the body with new temporary symbols in place of
/// the variables, to be evaluated next.
fn module(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let args = e.args();
    let [spec, body] = args else {
        let failure = match args.len() {
            n @ (0 | 1) => argument_minimum(system::Module, n, 2),
            n => argument_count(system::Module, n, 2),
        };
        return Ok(failure.into());
    };
    let variables = match variables(system::Module, spec) {
        Ok(variables) => variables,
        Err(failure) => return Ok(failure.into()),
    };
    let names: Vec<SymbolId> = variables.iter().map(|v| v.name).collect();
    let mut values = Vec::with_capacity(variables.len());
    for v in &variables {
        values.push(match v.value {
            Some(Value::Delayed(value)) => Some(value.clone()),
            Some(Value::Now(value)) => Some(ev.evaluate_nested(value)?),
            None => None,
        });
    }
    let symbols = fresh(ev, &names);
    let room = ev.room();
    for (symbol, value) in symbols.iter().zip(values) {
        if let Some(value) = value {
            let id = symbol.as_symbol().expect("a symbol");
            let rule = Rule::new(symbol, &value, &room).map_err(|_| Stop::StackLimit)?;
            ev.session
                .define(id, Place::Own, rule, &room)
                .map_err(|_| Stop::StackLimit)?;
        }
    }
    let value = substitute_scoped(body, &names, &symbols, &room).map_err(|_| Stop::StackLimit)?;
    Ok(Outcome::Value(value))
}

/// `Block[spec, body]`: the value of the body evaluated with the
/// variables cleared and given their values, to be evaluated again once
/// they have back what they had.
fn block(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let args = e.args();
    let [spec, body] = args else {
        return Ok(argument_count(system::Block, args.len(), 2).into());
    };
    let variables = match variables(system::Block, spec) {
        Ok(variables) => variables,
        Err(failure) => return Ok(failure.into()),
    };
    for (v, item) in variables.iter().zip(spec.args()) {
        if ev.session.symbols.attributes(v.name).contains(Locked) {
            let name = Expr::symbol(v.name);
            let failure = match v.value {
                None => Failure::new(system::Block, "lockv", [name, spec.clone()]),
                Some(_) => Failure::new(system::Block, "lockt", [name, item.clone(), spec.clone()]),
            };
            return Ok(failure.into());
        }
    }
    let mut values = Vec::with_capacity(variables.len());
    for v in &variables {
        values.push(match v.value {
            Some(Value::Delayed(value)) => Some(value.clone()),
            Some(Value::Now(value)) => Some(ev.evaluate_nested(value)?),
            None => None,
        });
    }
    let session = &mut *ev.session;
    // The settings as they were, if a variable is one.
    let before = variables
        .iter()
        .any(|v| Setting::of(v.name).is_some())
        .then(|| (session.settings, session.contexts.clone()));
    let saved: Vec<_> = variables
        .iter()
        .map(|v| {
            let setting = Setting::of(v.name);
            if let Some(setting) = setting {
                setting.reset(session);
            }
            (v.name, session.symbols.take(v.name), setting)
        })
        .collect();
    session.stamp = EvalStamp::fresh();
    let value = local(ev, &variables, values, body);
    let session = &mut *ev.session;
    for (id, definitions, setting) in saved {
        session.symbols.put_back(id, definitions);
        if let (Some(setting), Some((settings, contexts))) = (setting, &before) {
            setting.restore(session, settings, contexts);
        }
    }
    session.stamp = EvalStamp::fresh();
    Ok(match value? {
        Ok(value) => Outcome::Value(value),
        Err(failure) => failure.into(),
    })
}

/// `Block`'s body evaluated once its variables, cleared, have their
/// `values`; the failure of a value a setting cannot take.
fn local(
    ev: &mut Evaluator<'_>,
    variables: &[Variable<'_>],
    values: Vec<Option<Expr>>,
    body: &Expr,
) -> eval::Result<Result<Expr, Failure>> {
    let room = ev.room();
    for (v, value) in variables.iter().zip(values) {
        let Some(value) = value else { continue };
        if let Some(setting) = Setting::of(v.name) {
            if let Err(failure) = setting.set(ev.session, &value) {
                return Ok(Err(failure));
            }
            continue;
        }
        let rule = Rule::new(&Expr::symbol(v.name), &value, &room).map_err(|_| Stop::StackLimit)?;
        ev.session
            .define(v.name, Place::Own, rule, &room)
            .map_err(|_| Stop::StackLimit)?;
    }
    ev.evaluate_nested(body).map(Ok)
}

/// New temporary symbols for the variables `names`, numbered by
/// `$ModuleNumber`: the first number from it on for which none of their
/// names exists, after which it goes on.
fn fresh(ev: &mut Evaluator<'_>, names: &[SymbolId]) -> Vec<Expr> {
    'numbers: loop {
        let settings = &mut ev.session.settings;
        let n = settings.module_number;
        settings.module_number = n.saturating_add(1);
        let numbered: Vec<String> = names.iter().map(|&v| numbered(v, n)).collect();
        if numbered.iter().any(|name| SymbolId::lookup(name).is_some()) {
            continue;
        }
        let mut symbols = Vec::with_capacity(names.len());
        for name in &numbered {
            // Another session may have taken the name meanwhile.
            let Ok(id) = SymbolId::intern_temporary(name) else {
                continue 'numbers;
            };
            ev.session.symbols.add_temporary(id);
            symbols.push(Expr::symbol(id));
        }
        return symbols;
    }
}

/// The full name of `Module`'s `n`-th symbol for the variable `v`:
/// ``x$12`` in `x`'s context, and ``x$12`` for `x$` too, as in
/// Mathematica.
fn numbered(v: SymbolId, n: u64) -> String {
    let name = v.name();
    let dollar = if name.short().ends_with('$') { "" } else { "$" };
    format!("{}{}{dollar}{n}", name.context(), name.short())
}

/// A local variable with its value, if it has one.
struct Variable<'a> {
    name: SymbolId,
    value: Option<Value<'a>>,
}

/// The value of a local variable.
#[derive(Clone, Copy)]
enum Value<'a> {
    /// `x = v`: evaluated first.
    Now(&'a Expr),
    /// `x := v`: as it is.
    Delayed(&'a Expr),
}

/// The variables of `spec`, the list of local variables of a call of `f`,
/// or the failure of a malformed one. `Module`'s and `Block`'s may have
/// no value; `With`'s must.
fn variables(f: SymbolId, spec: &Expr) -> Result<Vec<Variable<'_>>, Failure> {
    if !spec.has_head(system::List) {
        return Err(Failure::new(f, "lvlist", [spec.clone()]));
    }
    let bare = f != system::With;
    let mut variables: Vec<Variable<'_>> = Vec::with_capacity(spec.args().len());
    for v in spec.args() {
        let (lhs, value) = match v.args() {
            [lhs, value] if v.has_head(system::Set) => (lhs, Some(Value::Now(value))),
            [lhs, value] if v.has_head(system::SetDelayed) => (lhs, Some(Value::Delayed(value))),
            _ if bare && v.as_symbol().is_some() => (v, None),
            _ if bare => return Err(Failure::new(f, "lvsym", [spec.clone(), v.clone()])),
            _ => return Err(Failure::new(f, "lvws", [v.clone(), spec.clone()])),
        };
        let Some(name) = lhs.as_symbol() else {
            let params = [spec.clone(), v.clone(), lhs.clone()];
            return Err(Failure::new(f, "lvset", params));
        };
        if variables.iter().any(|w| w.name == name) {
            return Err(Failure::new(f, "dup", [lhs.clone(), spec.clone()]));
        }
        variables.push(Variable { name, value });
    }
    Ok(variables)
}

#[cfg(test)]
mod tests;
