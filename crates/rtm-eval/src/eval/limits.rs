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
//! - `$MatchStepLimit`: how many steps one match of a pattern against an
//!   expression may take (RFC 0007, "Pattern matching").
//! - The stack: an evaluation that would need more of the kernel thread's
//!   stack than it has stops instead of crashing the process.
//! - An abort, asked for through an `AbortHandle`.
//!
//! Each ends the whole statement: a limit gives a `Failure` and its
//! message, an abort `$Aborted`.

use std::hint::black_box;

use rtm_core::{Expr, SymbolId, system};

use crate::builtins::{MessageText, error};
use crate::failure::{Failure, count};
use crate::kernel::STACK_SIZE;
use crate::session::Settings;

/// The limits' messages: Mathematica's, and RT-Math's own for the stack
/// (Mathematica's kernel crashes instead).
pub(crate) const MESSAGES: &[(SymbolId, &[MessageText])] = &[
    (
        system::DollarRecursionLimit,
        &[error("reclim", "Recursion depth of `1` exceeded.")],
    ),
    (
        system::DollarIterationLimit,
        &[error("itlim", "Iteration limit of `1` exceeded.")],
    ),
    (
        system::DollarMatchStepLimit,
        &[error("mslim", "Match step limit of `1` exceeded.")],
    ),
    (
        system::General,
        &[error(
            "stack",
            "The evaluation nests too deeply for the kernel's stack.",
        )],
    ),
];

/// Why an evaluation stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// An abort was asked for.
    Aborted,
    /// `$RecursionLimit` was reached.
    RecursionLimit,
    /// `$IterationLimit` was reached.
    IterationLimit,
    /// A match took more steps than `$MatchStepLimit`.
    MatchStepLimit,
    /// The stack of the kernel thread would not have been enough.
    StackLimit,
}

impl Stop {
    /// The failure of a statement stopped for this reason, with the
    /// session's `settings`; `None` for an abort, whose value is
    /// `$Aborted`.
    pub(crate) fn failure(self, settings: &Settings) -> Option<Failure> {
        Some(match self {
            Stop::Aborted => return None,
            Stop::RecursionLimit => Failure::new(
                system::DollarRecursionLimit,
                "reclim",
                [count(settings.recursion_limit)],
            ),
            Stop::IterationLimit => Failure::new(
                system::DollarIterationLimit,
                "itlim",
                [count(settings.iteration_limit)],
            ),
            Stop::MatchStepLimit => Failure::new(
                system::DollarMatchStepLimit,
                "mslim",
                [Expr::number(rtm_num::Integer::from(
                    settings.match_step_limit,
                ))],
            ),
            Stop::StackLimit => Failure::new(system::General, "stack", []),
        })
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
#[derive(Debug, Clone, Copy)]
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
