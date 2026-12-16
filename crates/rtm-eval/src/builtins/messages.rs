// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Messages: `Message`, `MessageName` and the message log (RFC 0007,
//! "Messages and failures").

use rtm_core::Attribute::{HoldFirst, Protected, ReadProtected};
use rtm_core::{Expr, SymbolId, system};

use super::{Builtin, MessageText, Outcome, REGISTRY, error};
use crate::definitions::Place;
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, Severity};

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Message,
        attributes: &[HoldFirst, Protected],
        messages: MESSAGE,
        function: Some(message),
        value: None,
    },
    Builtin {
        symbol: system::MessageName,
        attributes: &[HoldFirst, Protected, ReadProtected],
        messages: &[],
        function: Some(message_name),
        value: None,
    },
    // Their attributes are Mathematica's: none.
    Builtin {
        symbol: system::DollarMessageList,
        attributes: &[],
        messages: &[],
        function: None,
        value: Some(message_list),
    },
    Builtin {
        symbol: system::DollarMessageFailures,
        attributes: &[],
        messages: &[],
        function: None,
        value: Some(message_failures),
    },
];

const MESSAGE: &[MessageText] = &[error(
    "name",
    "Message name `1` is not of the form symbol::name or symbol::name::language.",
)];

/// `Message[f::tag, args…]`: issues the message `f::tag`, its `` `n` ``
/// filled with the `n`th of `args`, and gives `Null`. The message's
/// severity is the registered one; a message not registered is an error.
fn message(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let Some((name, params)) = e.args().split_first() else {
        let failure = Failure::new(
            system::Message,
            "argm",
            [Expr::symbol(system::Message), Expr::from(1)],
        );
        return Ok(failure.into());
    };
    let Some((symbol, tag)) = name_parts(name) else {
        return Ok(Failure::new(system::Message, "name", [name.clone()]).into());
    };
    let severity = REGISTRY
        .message(symbol, tag)
        .map_or(Severity::Error, |m| m.severity);
    let mut failure = Failure::new(symbol, tag.to_owned(), params.iter().cloned());
    failure.location = ev.location();
    ev.session.message(&failure, severity, None);
    Ok(Outcome::Value(Expr::symbol(system::Null)))
}

/// `f::tag`: the text of the message `f` itself has (not `General`), as
/// in Mathematica: the session's (`f::tag = "…"`), else the registered
/// one; otherwise it stays as it is.
fn message_name(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let Some((symbol, tag)) = name_parts(e) else {
        return Ok(Outcome::Unevaluated);
    };
    if let Some(rules) = ev.session.symbols.rules(symbol, Place::Message)
        && let Some(text) = ev.apply_rules(&rules, e)?
    {
        return Ok(Outcome::Value(text));
    }
    Ok(match REGISTRY.own_message(symbol, tag) {
        Some(message) => Outcome::Value(Expr::string(message.text)),
        None => Outcome::Unevaluated,
    })
}

/// The symbol and tag of `f::tag` or `f::tag::language`.
fn name_parts(e: &Expr) -> Option<(SymbolId, &str)> {
    if !e.has_head(system::MessageName) {
        return None;
    }
    match e.args() {
        [symbol, tag] | [symbol, tag, _] => Some((symbol.as_symbol()?, tag.as_str()?)),
        _ => None,
    }
}

/// `$MessageList`: `HoldForm[f::tag]` for each message of the statement
/// being evaluated.
fn message_list(ev: &mut Evaluator<'_>) -> Expr {
    Expr::normal(system::List, ev.session.log.names.iter().cloned())
}

/// `$MessageFailures`: what each message of the statement being evaluated
/// is logged as, a `Failure` or a `Warning` *(decided 2026-12-15)*.
fn message_failures(ev: &mut Evaluator<'_>) -> Expr {
    Expr::normal(system::List, ev.session.log.failures.iter().cloned())
}
