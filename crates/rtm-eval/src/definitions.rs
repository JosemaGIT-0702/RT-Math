// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Definitions: rules and the lists a symbol keeps them in (RFC 0007,
//! "Definitions").
//!
//! A symbol's [`Definitions`] are its rules at each [`Place`]: own values
//! (`x = 1`), down-values (`f[x_] := …`), up-values (`g[f] ^= …`),
//! sub-values (`f[a][x_] := …`), defaults (`Default[f] = 0`) and message
//! texts (`f::tag = "…"`).
//!
//! A [`Rules`] list keeps the rules whose left side is literal (`f[1] =
//! 5`) in a hash table, tried first by exact lookup, and the others in
//! the order of [`order`]: more specific first, otherwise the order they
//! were entered in. A rule whose left side is the same as an existing
//! one's ([`order::same_lhs`]) replaces it in place.

mod order;

use std::collections::HashMap;
use std::rc::Rc;

use rtm_core::{Expr, system};
use rtm_pattern::{Pattern, PatternError, Template};

/// A rule: a left side, analyzed, and a right side ready to take the
/// values of a match.
#[derive(Debug)]
pub(crate) struct Rule {
    pub(crate) pattern: Pattern,
    pub(crate) rhs: Template,
    /// Whether the rule was written `lhs := rhs /; test`: its left side
    /// is then `lhs /; test`.
    condition_on_right: bool,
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
        Ok(Rule {
            pattern,
            rhs,
            condition_on_right: false,
        })
    }

    /// The rule `lhs :> rhs /; test`, which is `lhs /; test :> rhs`.
    ///
    /// # Errors
    ///
    /// When `lhs` is a malformed pattern.
    pub(crate) fn conditional(lhs: Expr, rhs: &Expr, test: &Expr) -> Result<Rule, PatternError> {
        let lhs = Expr::normal(system::Condition, [lhs, test.clone()]);
        let mut rule = Rule::new(&lhs, rhs)?;
        rule.condition_on_right = true;
        Ok(rule)
    }

    /// The left side, the condition on the right side included.
    pub(crate) fn lhs(&self) -> &Expr {
        self.pattern.expr()
    }

    /// The rule as `DownValues` and the like show it, as it was written:
    /// `HoldPattern[lhs] :> rhs`.
    pub(crate) fn shown(&self) -> Expr {
        let (lhs, rhs) = match (self.condition_on_right, self.lhs().args()) {
            (true, [lhs, test]) => (
                lhs.clone(),
                Expr::normal(system::Condition, [self.rhs.expr().clone(), test.clone()]),
            ),
            _ => (self.lhs().clone(), self.rhs.expr().clone()),
        };
        let lhs = Expr::normal(system::HoldPattern, [lhs]);
        Expr::normal(system::RuleDelayed, [lhs, rhs])
    }
}

/// The symbol definitions for `e` attach to as an argument (its up-values)
/// or as a head (its sub-values): a symbol itself, a call's innermost head
/// if a symbol, and an atom's head (`Integer` for `1`).
pub(crate) fn tag(e: &Expr) -> Option<rtm_core::SymbolId> {
    let e = innermost(e);
    e.as_symbol().or_else(|| order::atom_head(e))
}

/// The innermost head of `e`: `f` for `f[a][b]`; `e` itself for an atom.
pub(crate) fn innermost(mut e: &Expr) -> &Expr {
    while let Some(head) = e.head() {
        e = head;
    }
    e
}

/// Where a definition attaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// `x = …`: tried when the symbol is evaluated.
    Own,
    /// `f[…] = …`: tried for calls of the symbol.
    Down,
    /// `g[…, f, …] ^= …` or `f /: g[f[…]] = …`: tried for calls with the
    /// symbol as an argument or the head of one.
    Up,
    /// `f[…][…] = …`: tried for calls whose head is a call of the symbol.
    Sub,
    /// `Default[f, …] = …`: the values of missing optional arguments.
    Default,
    /// `f::tag = …`: message texts.
    Message,
}

impl Place {
    /// Every place.
    pub(crate) const ALL: [Place; 6] = [
        Place::Own,
        Place::Down,
        Place::Up,
        Place::Sub,
        Place::Default,
        Place::Message,
    ];

    /// The places `Clear` empties: all but defaults and messages.
    pub(crate) const VALUES: [Place; 4] = [Place::Own, Place::Down, Place::Up, Place::Sub];
}

/// The definitions of a symbol. Each list is shared, so that the
/// evaluator can try it while a rule's condition changes definitions.
#[derive(Debug, Clone, Default)]
pub(crate) struct Definitions {
    rules: [Rc<Rules>; Place::ALL.len()],
}

impl Definitions {
    /// The rules attached at `place`.
    pub(crate) fn rules(&self, place: Place) -> &Rc<Rules> {
        &self.rules[place as usize]
    }

    /// The rules attached at `place`, to change: copied first if the
    /// evaluator is trying them.
    pub(crate) fn rules_mut(&mut self, place: Place) -> &mut Rules {
        Rc::make_mut(&mut self.rules[place as usize])
    }

    /// Replaces the rules attached at `place`.
    pub(crate) fn set_rules(&mut self, place: Place, rules: Rules) {
        self.rules[place as usize] = Rc::new(rules);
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

    /// Adds `rule` after the others, or replaces the rule with the same left
    /// side: the order `DownValues[f] = {…}` gives.
    pub(crate) fn push(&mut self, rule: Rule) {
        let lhs = rule.lhs();
        if rule.pattern.literal().is_none()
            && let Some(i) = self
                .patterns
                .iter()
                .position(|r| order::same_lhs(r.lhs(), lhs))
        {
            self.patterns[i] = Rc::new(rule);
        } else if rule.pattern.literal().is_some() {
            self.insert(rule);
        } else {
            self.patterns.push(Rc::new(rule));
        }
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
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Rule> {
        self.literal.iter().chain(&self.patterns).map(|r| &**r)
    }
}

#[cfg(test)]
mod tests;
