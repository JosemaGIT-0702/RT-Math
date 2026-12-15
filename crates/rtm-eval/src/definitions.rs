// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Definitions: rules and the lists a symbol keeps them in (RFC 0007,
//! "Definitions").
//!
//! A [`Rules`] list keeps the rules whose left side is literal (`f[1] =
//! 5`) in a hash table, tried first by exact lookup, and the others in
//! the order of [`order`]: more specific first, otherwise the order they
//! were entered in. A rule whose left side is the same as an existing
//! one's ([`order::same_lhs`]) replaces it in place.

mod order;

use std::collections::HashMap;
use std::rc::Rc;

use rtm_core::Expr;
use rtm_pattern::{Pattern, PatternError, Template};

/// A rule: a left side, analyzed, and a right side ready to take the
/// values of a match.
#[derive(Debug)]
pub(crate) struct Rule {
    pub(crate) pattern: Pattern,
    pub(crate) rhs: Template,
}

impl Rule {
    /// The rule `lhs -> rhs`.
    ///
    /// # Errors
    ///
    /// When `lhs` is a malformed pattern.
    pub(crate) fn new(lhs: &Expr, rhs: &Expr) -> Result<Rule, PatternError> {
        let pattern = Pattern::new(lhs)?;
        let rhs = Template::new(rhs, pattern.names());
        Ok(Rule { pattern, rhs })
    }

    /// The left side as written.
    pub(crate) fn lhs(&self) -> &Expr {
        self.pattern.expr()
    }
}

/// A list of rules, in the order they are tried. Cloning it is cheap: the
/// rules are shared.
#[derive(Debug, Clone, Default)]
pub(crate) struct Rules {
    /// The rules with a literal left side, in the order entered.
    literal: Vec<Rc<Rule>>,
    /// Where each literal left side is in `literal`.
    index: HashMap<Expr, usize>,
    /// The other rules, in order.
    patterns: Vec<Rc<Rule>>,
}

impl Rules {
    /// Adds `rule`, or replaces the rule with the same left side.
    pub(crate) fn insert(&mut self, rule: Rule) {
        let rule = Rc::new(rule);
        if let Some(key) = rule.pattern.literal() {
            match self.index.get(key) {
                Some(&i) => self.literal[i] = rule,
                None => {
                    self.index.insert(key.clone(), self.literal.len());
                    self.literal.push(rule);
                }
            }
            return;
        }
        let lhs = rule.lhs();
        if let Some(i) = self
            .patterns
            .iter()
            .position(|r| order::same_lhs(r.lhs(), lhs))
        {
            self.patterns[i] = rule;
            return;
        }
        let at = self
            .patterns
            .iter()
            .position(|r| order::more_specific(lhs, r.lhs()))
            .unwrap_or(self.patterns.len());
        self.patterns.insert(at, rule);
    }

    /// The rule for exactly `e`, if a literal one has it as left side.
    pub(crate) fn literal(&self, e: &Expr) -> Option<&Rule> {
        self.index.get(e).map(|&i| &*self.literal[i])
    }

    /// The rules with patterns, in the order they are tried.
    pub(crate) fn patterns(&self) -> impl Iterator<Item = &Rule> {
        self.patterns.iter().map(|r| &**r)
    }

    /// Every rule, as `DownValues` lists them: the literal ones first.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Rule> {
        self.literal.iter().chain(&self.patterns).map(|r| &**r)
    }
}

#[cfg(test)]
mod tests;
