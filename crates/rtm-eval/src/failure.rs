// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Failures: what a built-in gives when it reports an error (RFC 0007,
//! "Messages and failures"; RFC 0002, deviation 15).
//!
//! Phase 2 step 5c builds the `Failure` value; step 5e prints and logs its
//! message and adds where it happened.

use rtm_core::{Expr, SymbolId, system};

/// An error reported by a built-in: the message `symbol::tag` with its
/// parameters, filling its `` `1` ``, `` `2` ``, … slots.
#[derive(Debug, Clone)]
pub(crate) struct Failure {
    pub(crate) symbol: SymbolId,
    pub(crate) tag: &'static str,
    pub(crate) params: Vec<Expr>,
}

impl Failure {
    pub(crate) fn new(
        symbol: SymbolId,
        tag: &'static str,
        params: impl IntoIterator<Item = Expr>,
    ) -> Failure {
        Failure {
            symbol,
            tag,
            params: params.into_iter().collect(),
        }
    }

    /// The `Failure` value, in Mathematica's layout:
    /// `Failure["tag", <|"MessageTemplate" :> f::tag, "MessageParameters"
    /// -> {…}|>]`.
    pub(crate) fn expr(&self) -> Expr {
        let name = Expr::normal(
            system::MessageName,
            [Expr::symbol(self.symbol), Expr::string(self.tag)],
        );
        let params = Expr::normal(system::List, self.params.iter().cloned());
        let rules = [
            Expr::normal(system::RuleDelayed, [Expr::string("MessageTemplate"), name]),
            Expr::normal(system::Rule, [Expr::string("MessageParameters"), params]),
        ];
        let details = Expr::association(rules).expect("rules");
        Expr::normal(system::Failure, [Expr::string(self.tag), details])
    }
}

/// The failure for a call of `f` with `given` arguments when `expected`
/// are: Mathematica's `argx`, `argr` or `argrx`.
pub(crate) fn argument_count(f: SymbolId, given: usize, expected: usize) -> Failure {
    let count = |n: usize| Expr::from(i64::try_from(n).unwrap_or(i64::MAX));
    let f_ = Expr::symbol(f);
    if expected == 1 {
        Failure::new(f, "argx", [f_, count(given)])
    } else if given == 1 {
        Failure::new(f, "argr", [f_, count(expected)])
    } else {
        Failure::new(f, "argrx", [f_, count(given), count(expected)])
    }
}
