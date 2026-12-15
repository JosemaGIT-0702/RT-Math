// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A session: everything a running RT-Math program changes (RFC 0007,
//! "Sessions"). It lives on the kernel's thread and nowhere else.

use rtm_core::{EvalStamp, Expr};
use rtm_lang::{Contexts, Parser};

use crate::kernel::{AbortHandle, Event, Input, Request};

/// The settings of a session, with Mathematica's names and defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    /// `$RecursionLimit`: how deeply evaluations may nest.
    pub(crate) recursion_limit: usize,
    /// `$IterationLimit`: how many times the result of a rule may be
    /// evaluated again for one expression.
    pub(crate) iteration_limit: usize,
    /// `$MatchStepLimit`: steps one pattern match may take (RFC 0007,
    /// "Pattern matching").
    pub(crate) match_step_limit: u64,
    /// `$MaxResultSize`: the estimated size, in bytes, of the largest
    /// result allowed (RFC 0007, "Resource limits").
    pub(crate) max_result_size: u64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            recursion_limit: 1024,
            iteration_limit: 4096,
            match_step_limit: 100_000_000,
            max_result_size: 2 << 30,
        }
    }
}

/// A session.
#[derive(Debug)]
#[expect(dead_code, reason = "the evaluation sequence uses them, step 5b")]
pub(crate) struct Session {
    /// `$Context` and `$ContextPath`.
    pub(crate) contexts: Contexts,
    /// The stamp of expressions evaluated under the current definitions;
    /// a fresh one whenever a definition, attribute or value changes.
    pub(crate) stamp: EvalStamp,
    pub(crate) settings: Settings,
    pub(crate) abort: AbortHandle,
}

impl Session {
    pub(crate) fn new(abort: AbortHandle) -> Session {
        Session {
            contexts: Contexts::default(),
            stamp: EvalStamp::fresh(),
            settings: Settings::default(),
            abort,
        }
    }

    /// Evaluates the input of `request`, sending its events. A caller that
    /// stopped listening does not stop the evaluation: its side effects
    /// still happen, in order.
    pub(crate) fn run(&mut self, request: Request) {
        self.abort.clear();
        let send = |event| {
            let _ = request.events.send(event);
        };
        match request.input {
            Input::Expr(e) => send(Event::Result(self.evaluate(&e))),
            Input::Source(src) => {
                let mut parser = Parser::new(&src);
                // Each statement is read with the contexts the ones before
                // left.
                while let Some(statement) = parser.next_statement(&self.contexts) {
                    match statement {
                        Ok(parsed) => send(Event::Result(self.evaluate(&parsed.expr))),
                        Err(error) => send(Event::SyntaxError(error)),
                    }
                }
            }
        }
    }

    /// Evaluates a top-level statement.
    ///
    /// Phase 2 step 5a: the evaluation sequence comes in step 5b; until
    /// then an expression is its own value.
    fn evaluate(&mut self, e: &Expr) -> Expr {
        e.clone()
    }
}
