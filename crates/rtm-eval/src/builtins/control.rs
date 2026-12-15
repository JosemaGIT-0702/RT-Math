// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Built-ins that control evaluation.

use rtm_core::{Expr, system};

use crate::eval::{self, Evaluator};

/// `Evaluate[x]` is `x`, once evaluated; `Evaluate[a, b]` is
/// `Sequence[a, b]`. (In a held argument the evaluator handles it.)
pub(crate) fn evaluate(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Option<Expr>> {
    Ok(Some(match e.args() {
        [x] => x.clone(),
        args => Expr::normal(system::Sequence, args.iter().cloned()),
    }))
}

/// `a; b; c` evaluates `a`, `b` and `c` in turn and gives the value of
/// `c`; `CompoundExpression[]` gives `Null`.
pub(crate) fn compound_expression(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Option<Expr>> {
    let mut value = Expr::symbol(system::Null);
    for a in e.args() {
        value = ev.evaluate_nested(a)?;
    }
    Ok(Some(value))
}
