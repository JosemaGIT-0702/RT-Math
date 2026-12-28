// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Contexts (RFC 0007, "Scoping and contexts"), as in Mathematica 15:
//! `$Context`, `$ContextPath`, `Begin`, `End`, `BeginPackage`,
//! `EndPackage` and `Context`.
//!
//! `$Context` and `$ContextPath` live in the session, and each statement
//! is read with them, so ``Begin["a`"]`` changes how the next statement
//! reads. They are assigned as variables ([`Setting`](super::assignment)),
//! and `Block` sets them back to their defaults, ``"Global`"`` and
//! ``{"System`", "Global`"}``, before giving them its values.
//!
//! ``Begin["a`"]`` makes ``a` `` the current context and `End[]` goes back
//! to the one before, giving the one it ends. ``BeginPackage["a`"]``
//! makes ``a` `` the current context, with only ``{"a`", "System`"}`` on
//! the path, and `EndPackage[]` goes back to the contexts before, with
//! ``a` `` first on the path. A context starting with a backtick is
//! relative to the current one: ``Begin["`Private`"]`` in ``a` `` is
//! ``a`Private` ``. `Context[x]` is the context of the symbol `x`, and
//! ``Context["x"]`` that of the symbol the name means, if one exists.

use rtm_core::Attribute::{HoldFirst, Protected};
use rtm_core::{Expr, ExprKind, system};

use super::{Builtin, MessageText, Outcome, error};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count, argument_minimum, argument_range, count};

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::DollarContext,
        attributes: &[],
        messages: &[error(
            "cxset",
            "Cannot set `1` to `2`; value is not a parsable context name ending in `3`.",
        )],
        function: None,
        value: Some(|ev| Expr::string(ev.session.contexts.context())),
    },
    Builtin {
        symbol: system::DollarContextPath,
        attributes: &[],
        messages: &[error(
            "cxlist",
            "Cannot set `1` to `2`; value must be a list of strings ending in `3`.",
        )],
        function: None,
        value: Some(|ev| Expr::normal(system::List, ev.session.contexts.path().map(Expr::string))),
    },
    Builtin {
        symbol: system::Begin,
        attributes: &[Protected],
        messages: &[CXT],
        function: Some(begin),
        value: None,
    },
    Builtin {
        symbol: system::End,
        attributes: &[Protected],
        messages: &[NOCTX],
        function: Some(end),
        value: None,
    },
    Builtin {
        symbol: system::BeginPackage,
        attributes: &[Protected],
        messages: &[CXT],
        function: Some(begin_package),
        value: None,
    },
    Builtin {
        symbol: system::EndPackage,
        attributes: &[Protected],
        messages: &[NOCTX],
        function: Some(end_package),
        value: None,
    },
    Builtin {
        symbol: system::Context,
        attributes: &[HoldFirst, Protected],
        messages: &[error("notfound", "Symbol `1` not found.")],
        function: Some(context),
        value: None,
    },
];

const CXT: MessageText = error(
    "cxt",
    "Invalid context specified at position `2` in `1`. A context must consist of valid symbol names separated by and ending with `3`.",
);
const NOCTX: MessageText = error("noctx", "No previous context defined.");

/// ``Begin["a`"]``: makes ``a` `` the current context and gives it.
fn begin(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let previous = ev.session.contexts.context().into();
    Ok(match starting(ev, system::Begin, e) {
        Ok(context) => {
            ev.session.begun.push(previous);
            Outcome::Value(Expr::string(context))
        }
        Err(failure) => failure.into(),
    })
}

/// `End[]`: goes back to the context before the last `Begin`, and gives
/// the one it ends.
fn end(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    if !e.args().is_empty() {
        return Ok(argument_count(system::End, e.args().len(), 0).into());
    }
    let Some(previous) = ev.session.begun.pop() else {
        return Ok(Failure::new(system::End, "noctx", []).into());
    };
    let ended = Expr::string(ev.session.contexts.context());
    let contexts = &mut ev.session.contexts;
    contexts
        .set_context(&previous)
        .expect("a context set before");
    Ok(Outcome::Value(ended))
}

/// ``BeginPackage["a`"]``: makes ``a` `` the current context, with only
/// ``a` `` and ``System` `` on the path, and gives it.
fn begin_package(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let previous = ev.session.contexts.clone();
    Ok(match starting(ev, system::BeginPackage, e) {
        Ok(context) => {
            let path = [context.as_str(), "System`"];
            let contexts = &mut ev.session.contexts;
            contexts.set_path(path).expect("contexts");
            ev.session
                .packages
                .push((previous, context.as_str().into()));
            Outcome::Value(Expr::string(context))
        }
        Err(failure) => failure.into(),
    })
}

/// `EndPackage[]`: goes back to the contexts before the last
/// `BeginPackage`, with its package's context first on the path.
fn end_package(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    if !e.args().is_empty() {
        return Ok(argument_count(system::EndPackage, e.args().len(), 0).into());
    }
    let Some((mut contexts, package)) = ev.session.packages.pop() else {
        return Ok(Failure::new(system::EndPackage, "noctx", []).into());
    };
    let rest = contexts.path().filter(|&c| c != &*package);
    let path: Vec<String> = std::iter::once(&*package)
        .chain(rest)
        .map(str::to_owned)
        .collect();
    contexts.set_path(path).expect("contexts");
    ev.session.contexts = contexts;
    Ok(Outcome::Value(Expr::symbol(system::Null)))
}

/// Makes the context `Begin` or `BeginPackage`, as `f` says, is given in
/// the call `e` the current one, and gives it; the failure of a call
/// without one.
fn starting(ev: &mut Evaluator<'_>, f: rtm_core::SymbolId, e: &Expr) -> Result<String, Failure> {
    let [arg] = e.args() else {
        return Err(match e.args().len() {
            0 if f == system::BeginPackage => argument_minimum(f, 0, 1),
            n => argument_count(f, n, 1),
        });
    };
    let invalid = || Failure::new(f, "cxt", [e.clone(), count(1), Expr::string("`")]);
    let name = arg.as_str().ok_or_else(invalid)?;
    let context = match name.strip_prefix('`') {
        Some(relative) => format!("{}{relative}", ev.session.contexts.context()),
        None => name.to_owned(),
    };
    let contexts = &mut ev.session.contexts;
    contexts.set_context(&context).map_err(|_| invalid())?;
    Ok(context)
}

/// `Context[]`: the current context; `Context[x]`: the context of the
/// symbol `x`, or of the symbol the name `x` means.
fn context(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let context = |id: rtm_core::SymbolId| Outcome::Value(Expr::string(id.name().context()));
    Ok(match e.args() {
        [] => Outcome::Value(Expr::string(ev.session.contexts.context())),
        [arg] => match arg.kind() {
            ExprKind::Symbol(id) => context(id),
            ExprKind::String(name) => match ev.session.contexts.find(name) {
                Some(id) => context(id),
                None => Failure::new(system::Context, "notfound", [arg.clone()]).into(),
            },
            _ => Failure::new(system::Context, "ssle", [e.clone(), count(1)]).into(),
        },
        args => argument_range(system::Context, args.len(), 0, 1).into(),
    })
}

#[cfg(test)]
mod tests;
