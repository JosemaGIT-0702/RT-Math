// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The evaluator as `rtm-pattern`'s [`Host`]: it evaluates conditions and
//! pattern tests, gives `Default` values, and counts the steps of a match
//! against `$MatchStepLimit` (RFC 0007, "Pattern matching").

use std::ops::ControlFlow::{self, Break};

use rtm_core::{Expr, SymbolId, system};
use rtm_pattern::{Bindings, Host, Pattern, Template};

use super::{Evaluator, Result, Stop};
use crate::definitions::Rules;

/// How often, in steps, a match checks the abort flag.
const ABORT_CHECKS: u64 = 1 << 12;

impl Host for Evaluator<'_> {
    type Error = Stop;

    fn condition(&mut self, test: &Template, bindings: &Bindings<'_>) -> Result<bool> {
        let test = test.instantiate(bindings);
        Ok(self.evaluate_nested(&test)?.is_symbol(system::True))
    }

    fn test(&mut self, test: &Expr, e: &Expr) -> Result<bool> {
        let call = Expr::normal(test.clone(), [e.clone()]);
        Ok(self.evaluate_nested(&call)?.is_symbol(system::True))
    }

    fn default_value(&mut self, _: SymbolId, _: usize, _: usize) -> Result<Option<Expr>> {
        // `Default` values come with definitions on `Default` (Phase 2
        // step 6c).
        Ok(None)
    }

    fn step(&mut self) -> Result<()> {
        self.match_steps += 1;
        if self.match_steps > self.session.settings.match_step_limit {
            return Err(Stop::MatchStepLimit);
        }
        if self.match_steps.is_multiple_of(ABORT_CHECKS) {
            self.check_abort()?;
        }
        Ok(())
    }
}

impl Evaluator<'_> {
    /// Calls `f` with each match of `pattern` against `e`, as
    /// [`Pattern::for_each_match`] does, with the steps counted afresh:
    /// `$MatchStepLimit` is per match of one pattern against one
    /// expression, a match inside a condition counting on its own.
    pub(crate) fn for_each_match<B>(
        &mut self,
        pattern: &Pattern,
        e: &Expr,
        f: impl FnMut(&Bindings<'_>) -> ControlFlow<B>,
    ) -> Result<ControlFlow<B>> {
        let outer = std::mem::replace(&mut self.match_steps, 0);
        let result = pattern.for_each_match(e, self, f);
        self.match_steps = outer;
        result
    }

    /// Whether `pattern` matches `e`.
    #[cfg_attr(not(test), expect(dead_code, reason = "MatchQ comes in step 6e"))]
    pub(crate) fn matches(&mut self, pattern: &Pattern, e: &Expr) -> Result<bool> {
        Ok(self.for_each_match(pattern, e, |_| Break(()))?.is_break())
    }

    /// The result of the first rule of `rules` that applies to `e`: the
    /// literal one for `e`, else the first pattern rule that matches, its
    /// right side given the values of the first match.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "definitions apply from step 6b")
    )]
    pub(crate) fn apply_rules(&mut self, rules: &Rules, e: &Expr) -> Result<Option<Expr>> {
        if let Some(rule) = rules.literal(e) {
            return Ok(Some(rule.rhs.expr().clone()));
        }
        for rule in rules.patterns() {
            let found =
                self.for_each_match(&rule.pattern, e, |b| Break(rule.rhs.instantiate(b)))?;
            if let Break(value) = found {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
pub(crate) mod tests;
