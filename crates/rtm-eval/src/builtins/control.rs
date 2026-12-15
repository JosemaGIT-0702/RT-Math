// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Built-ins that control evaluation.

use rtm_core::Attribute::{HoldAll, Protected, ReadProtected};
use rtm_core::{Expr, system};

use super::{Builtin, Outcome};
use crate::eval::{self, Evaluator};

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Evaluate,
        attributes: &[Protected],
        messages: &[],
        function: Some(evaluate),
        value: None,
    },
    Builtin {
        symbol: system::CompoundExpression,
        attributes: &[HoldAll, Protected, ReadProtected],
        messages: &[],
        function: Some(compound_expression),
        value: None,
    },
];

/// `Evaluate[x]` is `x`, once evaluated; `Evaluate[a, b]` is
/// `Sequence[a, b]`. (In a held argument the evaluator handles it.)
fn evaluate(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(Outcome::Value(match e.args() {
        [x] => x.clone(),
        args => Expr::normal(system::Sequence, args.iter().cloned()),
    }))
}

/// `a; b; c` evaluates `a`, `b` and `c` in turn and gives the value of
/// `c`; `CompoundExpression[]` gives `Null`.
fn compound_expression(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let mut value = Expr::symbol(system::Null);
    for a in e.args() {
        value = ev.evaluate_nested(a)?;
    }
    Ok(Outcome::Value(value))
}
