// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Built-in functions.
//!
//! Phase 2 step 5b has only the ones the evaluation sequence needs; the
//! registration table, with attributes and messages, comes in step 5c.

mod control;

use rtm_core::{Expr, SymbolId, system};

use crate::eval::{self, Evaluator};

/// A built-in function: given the call, with its arguments evaluated as
/// its attributes say, its value, or `None` if it does not apply and the
/// call stays as it is.
pub(crate) type Function = fn(&mut Evaluator<'_>, &Expr) -> eval::Result<Option<Expr>>;

/// The built-in function of `id`, if it has one.
pub(crate) fn find(id: SymbolId) -> Option<Function> {
    match id {
        system::Evaluate => Some(control::evaluate),
        system::CompoundExpression => Some(control::compound_expression),
        #[cfg(test)]
        _ => crate::eval::tests::builtin(id),
        #[cfg(not(test))]
        _ => None,
    }
}
