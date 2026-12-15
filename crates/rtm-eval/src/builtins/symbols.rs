// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Built-ins on whole symbols: `Clear`, `ClearAll`, `Protect` and
//! `Unprotect` (RFC 0007, "Definitions"). They take symbols, names and
//! name patterns (`"Global`*"`), and change nothing when an argument
//! fails.

use rtm_core::Attribute::{HoldAll, Locked, Protected};
use rtm_core::{Attributes, Expr, ExprKind, SymbolId, system};

use super::assignment::Limit;
use super::{Builtin, MessageText, Outcome, error};
use crate::definitions::Place;
use crate::eval::{self, Evaluator};
use crate::failure::Failure;

const SSYM: &[MessageText] = &[error(
    "ssym",
    "`1` is not a symbol or a valid string pattern.",
)];

const PSSL: &[MessageText] = &[error(
    "pssl",
    "`1` is not a string, symbol or list of strings and symbols.",
)];

pub(super) const BUILTINS: &[Builtin] = &[
    builtin(system::Clear, SSYM, clear),
    builtin(system::ClearAll, SSYM, clear_all),
    builtin(system::Protect, PSSL, protect),
    builtin(system::Unprotect, PSSL, unprotect),
];

const fn builtin(
    symbol: SymbolId,
    messages: &'static [MessageText],
    function: super::Function,
) -> Builtin {
    Builtin {
        symbol,
        attributes: &[HoldAll, Protected],
        messages,
        function: Some(function),
        value: None,
    }
}

/// `Clear[s, …]`: removes the values and definitions of the symbols `s`
/// (own values, down-values, up-values and sub-values), keeping their
/// attributes, defaults and messages, as in Mathematica.
fn clear(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    clear_symbols(ev, e, system::Clear)
}

/// `ClearAll[s, …]`: removes everything `Clear` does, and the attributes,
/// defaults and messages of the symbols too.
fn clear_all(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    clear_symbols(ev, e, system::ClearAll)
}

/// `Clear` or `ClearAll`, as `f` says.
fn clear_symbols(ev: &mut Evaluator<'_>, e: &Expr, f: SymbolId) -> eval::Result<Outcome> {
    let all = f == system::ClearAll;
    let mut ids = Vec::new();
    for arg in e.args() {
        match arg.kind() {
            ExprKind::Symbol(id) => ids.push(id),
            ExprKind::String(pattern) => ids.extend(names(ev, pattern)),
            _ => return Ok(Failure::new(f, "ssym", [arg.clone()]).into()),
        }
    }
    for &id in &ids {
        if Limit::of(id).is_some() {
            continue;
        }
        let attributes = ev.session.symbols.attributes(id);
        if attributes.contains(Protected) {
            return Ok(Failure::new(f, "wrsym", [Expr::symbol(id)]).into());
        }
        if all && attributes.contains(Locked) {
            return Ok(Failure::new(f, "locked", [Expr::symbol(id)]).into());
        }
    }
    for id in ids {
        if let Some(limit) = Limit::of(id) {
            limit.reset(&mut ev.session.settings);
            continue;
        }
        if all {
            ev.session.clear(id, &Place::ALL);
            ev.session.set_attributes(id, Attributes::EMPTY);
        } else {
            ev.session.clear(id, &Place::VALUES);
        }
    }
    Ok(Outcome::Value(Expr::symbol(system::Null)))
}

/// `Protect[s, …]`: gives the symbols `s` the attribute `Protected`, and
/// gives the names of those that did not have it.
fn protect(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    protection(ev, e, system::Protect)
}

/// `Unprotect[s, …]`: removes the attribute `Protected` from the symbols
/// `s`, and gives the names of those that had it.
fn unprotect(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    protection(ev, e, system::Unprotect)
}

/// `Protect` or `Unprotect`, as `f` says. Its arguments may also be lists
/// of symbols and names. A `Locked` symbol whose protection would change
/// is an error (Mathematica issues the message and goes on).
fn protection(ev: &mut Evaluator<'_>, e: &Expr, f: SymbolId) -> eval::Result<Outcome> {
    let protect = f == system::Protect;
    let mut ids = Vec::new();
    for arg in e.args() {
        let items = if arg.has_head(system::List) {
            arg.args()
        } else {
            core::slice::from_ref(arg)
        };
        for item in items {
            match item.kind() {
                ExprKind::Symbol(id) => ids.push(id),
                ExprKind::String(pattern) => ids.extend(names(ev, pattern)),
                _ => return Ok(Failure::new(f, "pssl", [item.clone()]).into()),
            }
        }
    }
    let mut changed: Vec<SymbolId> = Vec::new();
    for id in ids {
        let attributes = ev.session.symbols.attributes(id);
        if attributes.contains(Protected) != protect && !changed.contains(&id) {
            if attributes.contains(Locked) {
                return Ok(Failure::new(f, "locked", [Expr::symbol(id)]).into());
            }
            changed.push(id);
        }
    }
    let contexts = &ev.session.contexts;
    let names: Vec<Expr> = changed
        .iter()
        .map(|&id| {
            let name = id.name();
            Expr::string(if contexts.prints_short(id) {
                name.short()
            } else {
                name.as_str()
            })
        })
        .collect();
    for id in changed {
        let mut attributes = ev.session.symbols.attributes(id);
        if protect {
            attributes.insert(Protected);
        } else {
            attributes.remove(Protected);
        }
        ev.session.set_attributes(id, attributes);
    }
    Ok(Outcome::Value(Expr::normal(system::List, names)))
}

/// The symbols a name or name pattern stands for: a name is resolved in
/// the session's contexts; in a pattern, `*` stands for any characters and
/// `@` for one or more that are not uppercase letters, neither crossing a
/// context mark. A pattern without a context matches the symbols of
/// `$Context` and `$ContextPath` by their short names.
fn names(ev: &Evaluator<'_>, pattern: &str) -> Vec<SymbolId> {
    let contexts = &ev.session.contexts;
    if !pattern.contains(['*', '@']) {
        return contexts.resolve(pattern).into_iter().collect();
    }
    let qualified = pattern.contains('`');
    SymbolId::all()
        .filter(|id| {
            let name = id.name();
            if qualified {
                glob(pattern.as_bytes(), name.as_str().as_bytes())
            } else {
                let context = name.context();
                (contexts.context() == context || contexts.path().any(|c| c == context))
                    && glob(pattern.as_bytes(), name.short().as_bytes())
            }
        })
        .collect()
}

/// Whether the name `s` matches the name pattern `p` (see [`names`]).
fn glob(p: &[u8], s: &[u8]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((b'*', rest)) => (0..=s.len())
            .take_while(|&n| n == 0 || s[n - 1] != b'`')
            .any(|n| glob(rest, &s[n..])),
        Some((b'@', rest)) => (1..=s.len())
            .take_while(|&n| s[n - 1] != b'`' && !s[n - 1].is_ascii_uppercase())
            .any(|n| glob(rest, &s[n..])),
        Some((c, rest)) => s.first() == Some(c) && glob(rest, &s[1..]),
    }
}

#[cfg(test)]
mod tests;
