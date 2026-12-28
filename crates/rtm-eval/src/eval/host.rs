// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The evaluator as `rtm-pattern`'s [`Host`]: it evaluates conditions and
//! pattern tests, gives `Default` values and the attributes of heads, and
//! counts the steps of a match against `$MatchStepLimit` (RFC 0007,
//! "Pattern matching").

use std::ops::ControlFlow::{self, Break, Continue};

use rtm_core::{Attributes, Expr, SymbolId, system};
use rtm_pattern::{Bindings, Host, Part, Pattern, Template};

use super::{Evaluator, Result, Stop};
use crate::definitions::{Place, Rule, Rules};

/// How often, in steps, a match checks the abort flag.
const ABORT_CHECKS: u64 = 1 << 12;

impl Host for Evaluator<'_> {
    type Error = Stop;

    fn condition(&mut self, test: &Template, bindings: &Bindings<'_>) -> Result<bool> {
        let test = test
            .instantiate_guarded(bindings, &self.room())
            .ok_or(Stop::StackLimit)?;
        Ok(self.evaluate_nested(&test)?.is_symbol(system::True))
    }

    fn test(&mut self, test: &Expr, e: &Expr) -> Result<bool> {
        let call = Expr::normal(test.clone(), [e.clone()]);
        Ok(self.evaluate_nested(&call)?.is_symbol(system::True))
    }

    fn default_value(
        &mut self,
        head: SymbolId,
        position: usize,
        count: usize,
    ) -> Result<Option<Expr>> {
        let Some(rules) = self.session.symbols.rules(head, Place::Default) else {
            return Ok(None);
        };
        let f = Expr::symbol(head);
        let keys = [
            Expr::normal(system::Default, [f.clone()]),
            Expr::normal(
                system::Default,
                [f.clone(), crate::failure::count(position)],
            ),
            Expr::normal(
                system::Default,
                [
                    f,
                    crate::failure::count(position),
                    crate::failure::count(count),
                ],
            ),
        ];
        for key in &keys {
            if let Some(value) = self.apply_rules(&rules, key)? {
                return self.evaluate_nested(&value).map(Some);
            }
        }
        Ok(None)
    }

    fn step(&mut self) -> Result<()> {
        // A step is a level of the matcher's recursion.
        self.check_stack()?;
        self.match_steps += 1;
        if self.match_steps > self.session.settings.match_step_limit {
            self.stopped_with = Some(self.session.settings);
            return Err(Stop::MatchStepLimit);
        }
        if self.match_steps.is_multiple_of(ABORT_CHECKS) {
            self.check_abort()?;
        }
        Ok(())
    }

    fn deeper(&mut self) -> Result<()> {
        self.check_stack()
    }

    fn attributes(&mut self, head: SymbolId) -> Attributes {
        self.session.symbols.attributes(head)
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
    pub(crate) fn matches(&mut self, pattern: &Pattern, e: &Expr) -> Result<bool> {
        Ok(self.for_each_match(pattern, e, |_| Break(()))?.is_break())
    }

    /// Calls `f` with each match of `pattern` against a part of the `Flat`
    /// call `e`, as [`Pattern::for_each_part_match`] does, the steps
    /// counted afresh for all the parts together.
    pub(crate) fn for_each_part_match<B>(
        &mut self,
        pattern: &Pattern,
        e: &Expr,
        f: impl FnMut(Part<'_>, &Bindings<'_>) -> ControlFlow<B>,
    ) -> Result<ControlFlow<B>> {
        let outer = std::mem::replace(&mut self.match_steps, 0);
        let result = pattern.for_each_part_match(e, self, f);
        self.match_steps = outer;
        result
    }

    /// The result of the first rule of `rules` that applies to `e`: the
    /// literal one for `e`, else the first pattern rule that matches, its
    /// right side given the values of the first match.
    pub(crate) fn apply_rules(&mut self, rules: &Rules, e: &Expr) -> Result<Option<Expr>> {
        if let Some(rule) = rules.literal(e) {
            return Ok(Some(rule.rhs.expr().clone()));
        }
        for rule in rules.patterns() {
            if let Some(value) = self.apply_rule(rule, e)? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// Whether the symbol `head` has the `Flat` attribute.
    pub(crate) fn is_flat(&self, head: SymbolId) -> bool {
        self.session
            .symbols
            .attributes(head)
            .contains(rtm_core::Attribute::Flat)
    }

    /// [`apply_rules`](Self::apply_rules) for a call `e` of a `Flat` head:
    /// as in Mathematica, each rule in turn matches the whole of `e` or
    /// else a part of it (see [`apply_part`](Self::apply_part)) before
    /// the next rule is tried, the literal rules first.
    pub(crate) fn apply_flat_rules(&mut self, rules: &Rules, e: &Expr) -> Result<Option<Expr>> {
        let whole = rules.literal_position(e);
        for (i, rule) in rules.literals().enumerate() {
            if whole == Some(i) {
                return Ok(Some(rule.rhs.expr().clone()));
            }
            if let Some(value) = self.apply_part(rule, e)? {
                return Ok(Some(value));
            }
        }
        for rule in rules.patterns() {
            if let Some(value) = self.apply_rule(rule, e)? {
                return Ok(Some(value));
            }
            if let Some(value) = self.apply_part(rule, e)? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// `e` with the part that `rule` first matches replaced by its right
    /// side, if it matches a part of the `Flat` call `e`: `fl[a, b] -> x`
    /// turns `fl[a, b, c]` into `fl[x, c]`.
    pub(crate) fn apply_part(&mut self, rule: &Rule, e: &Expr) -> Result<Option<Expr>> {
        let Some(head) = rule.pattern.part_head() else {
            return Ok(None);
        };
        if !e.head().is_some_and(|h| h.is_symbol(head)) {
            return Ok(None);
        }
        let room = self.room();
        let found = self.for_each_part_match(&rule.pattern, e, |part, b| {
            Break(
                rule.rhs
                    .instantiate_guarded(b, &room)
                    .map(|v| part.replaced(v)),
            )
        })?;
        match found {
            Break(value) => value.map(Some).ok_or(Stop::StackLimit),
            Continue(()) => Ok(None),
        }
    }

    /// The right side of `rule` given the values of its first match
    /// against `e`, if it matches.
    pub(crate) fn apply_rule(&mut self, rule: &Rule, e: &Expr) -> Result<Option<Expr>> {
        let room = self.room();
        let found = self.for_each_match(&rule.pattern, e, |b| {
            Break(rule.rhs.instantiate_guarded(b, &room))
        })?;
        match found {
            Break(value) => value.map(Some).ok_or(Stop::StackLimit),
            Continue(()) => Ok(None),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
