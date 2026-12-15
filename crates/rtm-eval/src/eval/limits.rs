// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What ends an evaluation before its end (RFC 0007, "Limits").
//!
//! - `$IterationLimit`: how many times the results of rules are evaluated
//!   again for one expression (`h[n_] := h[n - 1]` uses one per call).
//! - `$RecursionLimit`: how deeply evaluations nest. As in Mathematica, a
//!   level is an evaluation started inside the evaluation of a rule's
//!   result (`g[n_] := 1 + g[n - 1]` uses one per call) or by a built-in
//!   for its held arguments (`CompoundExpression`); evaluating the parts
//!   of an expression as written costs nothing, so a deep expression
//!   without definitions evaluates at any depth.
//! - The stack: an evaluation that would need more of the kernel thread's
//!   stack than it has stops instead of crashing the process.
//! - An abort, asked for through an `AbortHandle`.
//!
//! Each ends the whole statement: a limit gives a `Failure`, an abort
//! `$Aborted`.

use std::hint::black_box;

use rtm_core::{Expr, system};

use crate::kernel::STACK_SIZE;

/// Why an evaluation stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// An abort was asked for.
    Aborted,
    /// `$RecursionLimit` was reached.
    RecursionLimit,
    /// `$IterationLimit` was reached.
    IterationLimit,
    /// The stack of the kernel thread would not have been enough.
    StackLimit,
}

impl Stop {
    /// The value of a statement stopped for this reason.
    ///
    /// The `Failure`s get their messages in Phase 2 step 5e.
    pub(crate) fn value(self) -> Expr {
        let tag = match self {
            Stop::Aborted => return Expr::symbol(system::DollarAborted),
            Stop::RecursionLimit => "RecursionLimit",
            Stop::IterationLimit => "IterationLimit",
            Stop::StackLimit => "StackLimit",
        };
        let empty = Expr::association([]).expect("no rules");
        Expr::normal(system::Failure, [Expr::string(tag), empty])
    }
}

/// The stack the evaluator leaves unused: room for the frames of the
/// kernel thread above the evaluator, and for the frames a built-in or a
/// pattern match pushes between two checks.
const MARGIN: usize = 16 << 20;

/// Checks how much of the kernel thread's stack the evaluation uses.
///
/// It compares the address of a local variable with the one it had when
/// the statement started, so it measures the stack really used, whatever
/// the frames of the evaluator, a built-in or the build profile cost.
#[derive(Debug)]
pub(crate) struct StackGuard {
    base: usize,
}

impl StackGuard {
    /// A guard for an evaluation starting at this point of the stack.
    pub(crate) fn here() -> StackGuard {
        StackGuard {
            base: stack_address(),
        }
    }

    /// Stops if the evaluation is near the end of the stack.
    #[inline]
    pub(crate) fn check(&self) -> Result<(), Stop> {
        if self.base.abs_diff(stack_address()) > STACK_SIZE - MARGIN {
            Err(Stop::StackLimit)
        } else {
            Ok(())
        }
    }
}

/// The address of a local variable: where the stack is now.
#[inline(always)]
fn stack_address() -> usize {
    let marker = 0u8;
    black_box(&marker) as *const u8 as usize
}
