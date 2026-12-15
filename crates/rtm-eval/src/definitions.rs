// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Definitions: rules and the lists a symbol keeps them in (RFC 0007,
//! "Definitions").
//!
//! A symbol's [`Definitions`] are its own values (`x = 1`, tried when `x`
//! is evaluated) and its down-values (`f[x_] := …`, tried for calls of
//! `f`).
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

/// Where a definition attaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// `x = …`: tried when the symbol is evaluated.
    Own,
    /// `f[…] = …`: tried for calls of the symbol.
    Down,
}

/// The definitions of a symbol. Each list is shared, so that the
/// evaluator can try it while a rule's condition changes definitions.
#[derive(Debug, Clone, Default)]
pub(crate) struct Definitions {
    own: Rc<Rules>,
    down: Rc<Rules>,
}

impl Definitions {
    /// The rules attached at `place`.
    pub(crate) fn rules(&self, place: Place) -> &Rc<Rules> {
        match place {
            Place::Own => &self.own,
            Place::Down => &self.down,
        }
    }

    /// The rules attached at `place`, to change: copied first if the
    /// evaluator is trying them.
    pub(crate) fn rules_mut(&mut self, place: Place) -> &mut Rules {
        Rc::make_mut(match place {
            Place::Own => &mut self.own,
            Place::Down => &mut self.down,
        })
    }

    /// Whether there are none.
    pub(crate) fn is_empty(&self) -> bool {
        self.own.is_empty() && self.down.is_empty()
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

    /// Removes the rule whose left side is the same as `lhs`; whether there
    /// was one.
    pub(crate) fn remove(&mut self, lhs: &Expr) -> bool {
        let Ok(pattern) = Pattern::new(lhs) else {
            return false;
        };
        if let Some(key) = pattern.literal() {
            let Some(i) = self.index.remove(key) else {
                return false;
            };
            self.literal.remove(i);
            for at in self.index.values_mut() {
                if *at > i {
                    *at -= 1;
                }
            }
            return true;
        }
        match self
            .patterns
            .iter()
            .position(|r| order::same_lhs(r.lhs(), lhs))
        {
            Some(i) => {
                self.patterns.remove(i);
                true
            }
            None => false,
        }
    }

    /// Whether there are no rules.
    pub(crate) fn is_empty(&self) -> bool {
        self.literal.is_empty() && self.patterns.is_empty()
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
    #[cfg_attr(not(test), expect(dead_code, reason = "DownValues comes in step 6c"))]
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Rule> {
        self.literal.iter().chain(&self.patterns).map(|r| &**r)
    }
}

#[cfg(test)]
mod tests;
