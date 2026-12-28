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
use rtm_pattern::{Pattern, PatternError, PatternErrorKind, Template};

/// A left side too deep for the stack to order definitions by: the
/// `General::stack` failure of the assignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TooDeep;

/// A rule: a left side, analyzed, and a right side ready to take the
/// values of a match.
#[derive(Debug)]
pub(crate) struct Rule {
    pub(crate) pattern: Pattern,
    pub(crate) rhs: Template,
    /// Whether the rule was written `lhs := rhs /; test`: its left side
    /// is then `lhs /; test`.
    condition_on_right: bool,
    /// What ordering needs of a pattern left side, worked out when the
    /// rule joins a [`Rules`] list.
    shape: Option<Box<order::Shape>>,
}

impl Rule {
    /// The rule `lhs -> rhs`. `room` is the evaluator's stack check
    /// ([`Pattern::guarded`]).
    ///
    /// # Errors
    ///
    /// When `lhs` is a malformed pattern, or either side is too deep for
    /// the stack.
    pub(crate) fn new(
        lhs: &Expr,
        rhs: &Expr,
        room: &dyn Fn() -> bool,
    ) -> Result<Rule, PatternError> {
        let pattern = Pattern::guarded(lhs, room)?;
        let rhs = Template::guarded(rhs, pattern.names(), room)?;
        Ok(Rule {
            pattern,
            rhs,
            condition_on_right: false,
            shape: None,
        })
    }

    /// The rule `lhs :> rhs /; test`, which is `lhs /; test :> rhs`.
    ///
    /// # Errors
    ///
    /// As [`new`](Self::new).
    pub(crate) fn conditional(
        lhs: Expr,
        rhs: &Expr,
        test: &Expr,
        room: &dyn Fn() -> bool,
    ) -> Result<Rule, PatternError> {
        let lhs = Expr::normal(system::Condition, [lhs, test.clone()]);
        let mut rule = Rule::new(&lhs, rhs, room)?;
        rule.condition_on_right = true;
        Ok(rule)
    }

    /// What ordering needs of the left side of a rule in the patterns of a
    /// [`Rules`] list.
    fn shape(&self) -> &order::Shape {
        self.shape
            .as_ref()
            .expect("a pattern rule in a list has a shape")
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
#[derive(Debug, Clone)]
pub(crate) struct Definitions {
    rules: [Rc<Rules>; Place::ALL.len()],
}

impl Default for Definitions {
    /// No rules: the places share one empty list, copied when one gets a
    /// rule ([`rules_mut`](Self::rules_mut)), so that a symbol with one
    /// definition makes and frees one list, not six.
    fn default() -> Definitions {
        thread_local! {
            static EMPTY: Rc<Rules> = Rc::default();
        }
        EMPTY.with(|empty| Definitions {
            rules: std::array::from_fn(|_| Rc::clone(empty)),
        })
    }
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

    /// Calls `f` with each expression the definitions hold, each handle
    /// once ([`Rules::for_each_expr`]).
    pub(crate) fn for_each_expr(&self, f: &mut dyn FnMut(&Expr)) {
        self.rules.iter().for_each(|r| r.for_each_expr(f));
    }

    /// Whether some of the rules are held elsewhere too
    /// ([`Rules::shared`]); the empty list every place starts with is not
    /// a rule.
    pub(crate) fn shared(&self) -> bool {
        self.rules
            .iter()
            .any(|r| !r.is_empty() && (Rc::strong_count(r) > 1 || r.shared()))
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
    /// Adds `rule`, or replaces the rule with the same left side. `room`
    /// is the evaluator's stack check, for comparing left sides.
    ///
    /// # Errors
    ///
    /// When the left sides are too deep to compare; nothing is added.
    pub(crate) fn insert(
        &mut self,
        mut rule: Rule,
        room: &dyn Fn() -> bool,
    ) -> Result<(), TooDeep> {
        if let Some(key) = rule.pattern.literal() {
            let key = key.clone();
            let rule = Rc::new(rule);
            match self.index.get(&key) {
                Some(&i) => self.literal[i] = rule,
                None => {
                    self.index.insert(key, self.literal.len());
                    self.literal.push(rule);
                }
            }
            return Ok(());
        }
        let shape = order::Shape::of(rule.lhs(), room)?;
        let lhs = rule.lhs();
        if let Some(i) = self.same(lhs, &shape, room)? {
            rule.shape = Some(Box::new(shape));
            self.patterns[i] = Rc::new(rule);
            return Ok(());
        }
        let mut at = self.patterns.len();
        for (i, r) in self.patterns.iter().enumerate() {
            if order::more_specific((lhs, &shape), (r.lhs(), r.shape()), room)? {
                at = i;
                break;
            }
        }
        rule.shape = Some(Box::new(shape));
        self.patterns.insert(at, Rc::new(rule));
        Ok(())
    }

    /// Where the pattern rule with the same left side as `lhs`, of shape
    /// `shape`, is.
    fn same(
        &self,
        lhs: &Expr,
        shape: &order::Shape,
        room: &dyn Fn() -> bool,
    ) -> Result<Option<usize>, TooDeep> {
        for (i, r) in self.patterns.iter().enumerate() {
            if order::same_lhs((r.lhs(), r.shape()), (lhs, shape), room)? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }

    /// Adds `rule` after the others, or replaces the rule with the same left
    /// side: the order `DownValues[f] = {…}` gives.
    ///
    /// # Errors
    ///
    /// As [`insert`](Self::insert).
    pub(crate) fn push(&mut self, mut rule: Rule, room: &dyn Fn() -> bool) -> Result<(), TooDeep> {
        if rule.pattern.literal().is_some() {
            return self.insert(rule, room);
        }
        let shape = order::Shape::of(rule.lhs(), room)?;
        let same = self.same(rule.lhs(), &shape, room)?;
        rule.shape = Some(Box::new(shape));
        match same {
            Some(i) => self.patterns[i] = Rc::new(rule),
            None => self.patterns.push(Rc::new(rule)),
        }
        Ok(())
    }

    /// Removes the rule whose left side is the same as `lhs`; whether there
    /// was one.
    ///
    /// # Errors
    ///
    /// As [`insert`](Self::insert).
    pub(crate) fn remove(&mut self, lhs: &Expr, room: &dyn Fn() -> bool) -> Result<bool, TooDeep> {
        let pattern = match Pattern::guarded(lhs, room) {
            Ok(pattern) => pattern,
            Err(error) if error.kind() == PatternErrorKind::TooDeep => return Err(TooDeep),
            Err(_) => return Ok(false),
        };
        if let Some(key) = pattern.literal() {
            let Some(i) = self.index.remove(key) else {
                return Ok(false);
            };
            self.literal.remove(i);
            for at in self.index.values_mut() {
                if *at > i {
                    *at -= 1;
                }
            }
            return Ok(true);
        }
        let shape = order::Shape::of(lhs, room)?;
        Ok(match self.same(lhs, &shape, room)? {
            Some(i) => {
                self.patterns.remove(i);
                true
            }
            None => false,
        })
    }

    /// Whether there are no rules.
    pub(crate) fn is_empty(&self) -> bool {
        self.literal.is_empty() && self.patterns.is_empty()
    }

    /// The rule for exactly `e`, if a literal one has it as left side.
    pub(crate) fn literal(&self, e: &Expr) -> Option<&Rule> {
        self.index.get(e).map(|&i| &*self.literal[i])
    }

    /// Where the literal rule for `e` is among [`literals`](Self::literals).
    pub(crate) fn literal_position(&self, e: &Expr) -> Option<usize> {
        self.index.get(e).copied()
    }

    /// The rules with a literal left side, in the order entered.
    pub(crate) fn literals(&self) -> impl Iterator<Item = &Rule> {
        self.literal.iter().map(|r| &**r)
    }

    /// The rules with patterns, in the order they are tried.
    pub(crate) fn patterns(&self) -> impl Iterator<Item = &Rule> {
        self.patterns.iter().map(|r| &**r)
    }

    /// Every rule, as `DownValues` lists them: the literal ones first.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Rule> {
        self.literal.iter().chain(&self.patterns).map(|r| &**r)
    }

    /// Calls `f` with each expression the rules hold, each handle once
    /// (see [`Pattern::for_each_expr`]). Whether a rule is also held
    /// elsewhere is [`shared`](Self::shared).
    pub(crate) fn for_each_expr(&self, f: &mut dyn FnMut(&Expr)) {
        for rule in self.literal.iter().chain(&self.patterns) {
            rule.pattern.for_each_expr(f);
            rule.rhs.for_each_expr(f);
        }
        for k in self.index.keys() {
            f(k);
        }
    }

    /// Whether one of the rules is held elsewhere too, as while the
    /// evaluator tries them.
    pub(crate) fn shared(&self) -> bool {
        let shared = |r: &Rc<Rule>| Rc::strong_count(r) > 1;
        self.literal.iter().any(shared) || self.patterns.iter().any(shared)
    }
}

#[cfg(test)]
mod tests;
