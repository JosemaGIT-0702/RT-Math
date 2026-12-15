// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Association`, which makes the association atom of `<|…|>` (RFC 0007,
//! "Associations"). The functions on associations come in Phase 2 step
//! 10.

use rtm_core::Attribute::{HoldAllComplete, Protected};
use rtm_core::{Expr, system};

use super::{Builtin, Outcome};
use crate::eval::{self, Evaluator};

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Association,
        attributes: &[HoldAllComplete, Protected],
        messages: &[],
        function: Some(association),
        value: None,
    },
    // How `Position` writes the place of a value; looking values up with
    // it comes with the functions on associations.
    Builtin {
        symbol: system::Key,
        attributes: &[Protected],
        messages: &[],
        function: None,
        value: None,
    },
];

/// `Association[rules…]`, as in Mathematica: it evaluates its arguments
/// itself, splicing sequences and flattening lists and associations into
/// their rules; a later rule for the same key takes the place of the
/// earlier one. With anything else than rules it stays as it is
/// (`Association[1, a -> 2]`).
fn association(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let mut rules = Vec::with_capacity(e.args().len());
    for a in e.args() {
        let value = ev.evaluate_nested(a)?;
        let parts = if value.has_head(system::Sequence) {
            value.args()
        } else {
            core::slice::from_ref(&value)
        };
        for part in parts {
            if !collect(part, &mut rules) {
                return Ok(Outcome::Unevaluated);
            }
        }
    }
    Ok(match Expr::association(rules) {
        Ok(a) => Outcome::Value(a),
        Err(_) => Outcome::Unevaluated,
    })
}

/// Pushes the rules `e` holds onto `rules`; false if it holds anything
/// else.
fn collect(e: &Expr, rules: &mut Vec<Expr>) -> bool {
    if let Some(a) = e.as_association() {
        rules.extend(a.rules().iter().cloned());
        true
    } else if e.has_head(system::List) {
        e.args().iter().all(|x| collect(x, rules))
    } else if (e.has_head(system::Rule) || e.has_head(system::RuleDelayed)) && e.args().len() == 2 {
        rules.push(e.clone());
        true
    } else {
        false
    }
}
