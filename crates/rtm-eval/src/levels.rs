// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Level specifications, as `Replace`, `Cases` and the like take them
//! (RFC 0007, "Pattern matching").
//!
//! The whole expression is at level 0, its arguments at level 1, and so
//! on. A negative level `-d` stands for the parts of depth `d`: an atom
//! has depth 1, a call one more than its deepest argument (heads do not
//! count). The values of an association are parts of it, as in
//! Mathematica.

use std::ops::ControlFlow::{self, Break, Continue};

use rtm_core::{Expr, ExprKind, system};

use crate::failure::count;

/// One end of a range of levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    /// Level `n`.
    Level(usize),
    /// Level `-d`: parts of depth `d`.
    Depth(usize),
    /// `Infinity`.
    Infinity,
}

/// A level specification: a range of levels, and whether heads are parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Levels {
    min: Bound,
    max: Bound,
    heads: bool,
}

impl Levels {
    /// The levels of `spec`: `n` (levels 1 to `n`), `{n}`, `{m, n}`,
    /// `Infinity` (levels 1 and below) or `All` (levels 0 and below);
    /// `None` when it is none of these.
    pub(crate) fn new(spec: &Expr, heads: bool) -> Option<Levels> {
        let (min, max) = if spec.is_symbol(system::All) {
            (Bound::Level(0), Bound::Infinity)
        } else if spec.has_head(system::List) {
            match spec.args() {
                [n] => (bound(n)?, bound(n)?),
                [m, n] => (bound(m)?, bound(n)?),
                _ => return None,
            }
        } else {
            (Bound::Level(1), bound(spec)?)
        };
        Some(Levels { min, max, heads })
    }

    /// Level 0 only: the whole expression.
    pub(crate) const WHOLE: Levels = Levels {
        min: Bound::Level(0),
        max: Bound::Level(0),
        heads: false,
    };

    /// Level 1 only: the arguments.
    pub(crate) const fn arguments(heads: bool) -> Levels {
        Levels {
            min: Bound::Level(1),
            max: Bound::Level(1),
            heads,
        }
    }

    /// Every level, from 0.
    pub(crate) const fn all(heads: bool) -> Levels {
        Levels {
            min: Bound::Level(0),
            max: Bound::Infinity,
            heads,
        }
    }

    /// Whether a part at `level`, of depth `depth`, is in the range.
    fn contains(&self, level: usize, depth: usize) -> bool {
        let above = match self.min {
            Bound::Level(m) => level >= m,
            Bound::Depth(d) => depth <= d,
            Bound::Infinity => false,
        };
        let below = match self.max {
            Bound::Level(n) => level <= n,
            Bound::Depth(d) => depth >= d,
            Bound::Infinity => true,
        };
        above && below
    }

    /// Whether the parts below `level` can be in the range.
    fn deeper(&self, level: usize) -> bool {
        !matches!(self.max, Bound::Level(n) if level >= n)
    }

    /// Whether some bound needs the depths of parts.
    fn uses_depth(&self) -> bool {
        matches!(self.min, Bound::Depth(_)) || matches!(self.max, Bound::Depth(_))
    }

    /// Maps the parts of `e` in the range with `f`, the deepest first: a
    /// part is given to `f` with its own parts already mapped. `f` gives
    /// `None` to leave a part as it is. Gives `None` when nothing changed.
    /// `guard` is called on entering each part, to stop before the stack
    /// runs out.
    pub(crate) fn map<E>(
        &self,
        e: &Expr,
        guard: &impl Fn() -> Result<(), E>,
        f: &mut impl FnMut(&Expr) -> Result<Option<Expr>, E>,
    ) -> Result<Option<Expr>, E> {
        Ok(self.walk(e, 0, guard, f)?.0)
    }

    /// [`map`](Self::map) for the part `e` at `level`: the new part, if
    /// it changed, and the depth of `e`.
    fn walk<E>(
        &self,
        e: &Expr,
        level: usize,
        guard: &impl Fn() -> Result<(), E>,
        f: &mut impl FnMut(&Expr) -> Result<Option<Expr>, E>,
    ) -> Result<(Option<Expr>, usize), E> {
        guard()?;
        let mut depth = 1;
        let mut changed = None;
        if self.deeper(level) || self.uses_depth() {
            match e.kind() {
                ExprKind::Normal { head, args } => {
                    let new_head = if self.heads {
                        self.walk(head, level + 1, guard, f)?.0
                    } else {
                        None
                    };
                    let mut new_args: Option<Vec<Expr>> = None;
                    for (i, arg) in args.iter().enumerate() {
                        let (new, d) = self.walk(arg, level + 1, guard, f)?;
                        depth = depth.max(d + 1);
                        if let Some(new) = new {
                            new_args.get_or_insert_with(|| args.to_vec())[i] = new;
                        }
                    }
                    if new_head.is_some() || new_args.is_some() {
                        changed = Some(Expr::normal(
                            new_head.unwrap_or_else(|| head.clone()),
                            new_args.unwrap_or_else(|| args.to_vec()),
                        ));
                    }
                }
                ExprKind::Association(association) => {
                    let mut new_rules: Option<Vec<Expr>> = None;
                    for (i, rule) in association.rules().iter().enumerate() {
                        let [key, value] = rule.args() else { continue };
                        let (new, d) = self.walk(value, level + 1, guard, f)?;
                        depth = depth.max(d + 1);
                        if let Some(new) = new {
                            let head = rule.head().expect("a rule").clone();
                            new_rules.get_or_insert_with(|| association.rules().to_vec())[i] =
                                Expr::normal(head, [key.clone(), new]);
                        }
                    }
                    if let Some(rules) = new_rules {
                        changed = Some(Expr::association(rules).expect("rules"));
                    }
                }
                _ => {}
            }
        }
        if self.contains(level, depth) {
            let part = changed.as_ref().unwrap_or(e);
            if let Some(new) = f(part)? {
                changed = Some(new);
            }
        }
        Ok((changed, depth))
    }

    /// Gives `f` each part of `e` in the range, with its position, in
    /// Mathematica's order: depth first, a part after its own parts, a
    /// head before the arguments. `f` breaks to stop early. `guard` is
    /// called on entering each part, to stop before the stack runs out.
    pub(crate) fn visit<B, E>(
        &self,
        e: &Expr,
        guard: &impl Fn() -> Result<(), E>,
        f: &mut impl FnMut(&Expr, &[Step]) -> Result<ControlFlow<B>, E>,
    ) -> Result<ControlFlow<B>, E> {
        let mut position = Vec::new();
        Ok(self.tour(e, 0, &mut position, guard, f)?.0)
    }

    /// [`visit`](Self::visit) for the part `e` at `position`: whether to
    /// go on, and the depth of `e`.
    fn tour<B, E>(
        &self,
        e: &Expr,
        level: usize,
        position: &mut Vec<Step>,
        guard: &impl Fn() -> Result<(), E>,
        f: &mut impl FnMut(&Expr, &[Step]) -> Result<ControlFlow<B>, E>,
    ) -> Result<(ControlFlow<B>, usize), E> {
        guard()?;
        let mut depth = 1;
        if self.deeper(level) || self.uses_depth() {
            let mut inner = |part: &Expr, step, position: &mut Vec<Step>| {
                position.push(step);
                let result = self.tour(part, level + 1, position, guard, f);
                position.pop();
                result
            };
            match e.kind() {
                ExprKind::Normal { head, args } => {
                    if self.heads
                        && let (Break(b), _) = inner(head, Step::Head, position)?
                    {
                        return Ok((Break(b), depth));
                    }
                    for (i, arg) in args.iter().enumerate() {
                        let (flow, d) = inner(arg, Step::Arg(i), position)?;
                        if let Break(b) = flow {
                            return Ok((Break(b), depth));
                        }
                        depth = depth.max(d + 1);
                    }
                }
                ExprKind::Association(association) => {
                    for (i, rule) in association.rules().iter().enumerate() {
                        let [_, value] = rule.args() else { continue };
                        let (flow, d) = inner(value, Step::Value(i), position)?;
                        if let Break(b) = flow {
                            return Ok((Break(b), depth));
                        }
                        depth = depth.max(d + 1);
                    }
                }
                _ => {}
            }
        }
        if self.contains(level, depth) {
            return Ok((f(e, position)?, depth));
        }
        Ok((Continue(()), depth))
    }
}

/// A step from a part to one of its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Step {
    /// To the head.
    Head,
    /// To the argument with this index (from 0).
    Arg(usize),
    /// To the value of the association entry with this index (from 0).
    Value(usize),
}

/// The position `steps` in `e` as Mathematica writes it: `{2, 1}`, `0`
/// for a head, `Key[k]` for an association's value.
pub(crate) fn position(e: &Expr, steps: &[Step]) -> Expr {
    let mut part = e;
    let mut indices = Vec::with_capacity(steps.len());
    for &step in steps {
        let (index, next) = match step {
            Step::Head => (count(0), part.head().expect("a call")),
            Step::Arg(i) => (count(i + 1), &part.args()[i]),
            Step::Value(i) => {
                let rule = &part.as_association().expect("an association").rules()[i];
                let key = Expr::normal(system::Key, [rule.args()[0].clone()]);
                (key, &rule.args()[1])
            }
        };
        indices.push(index);
        part = next;
    }
    Expr::normal(system::List, indices)
}

/// `e` without the parts at `positions`, sorted (a part's own parts with
/// it): an argument or an association entry is dropped, a head leaves its
/// arguments as a `Sequence`. The whole expression is never dropped.
pub(crate) fn delete(e: &Expr, positions: &[&[Step]]) -> Expr {
    debug_assert!(positions.is_sorted());
    // The positions of `e`'s parts, grouped by their first step.
    let mut groups: Vec<(Step, Vec<&[Step]>)> = Vec::new();
    for position in positions {
        let Some((&first, rest)) = position.split_first() else {
            continue;
        };
        match groups.last_mut() {
            Some((step, rests)) if *step == first => rests.push(rest),
            _ => groups.push((first, vec![rest])),
        }
    }
    if groups.is_empty() {
        return e.clone();
    }
    // A part goes when a position is the part itself.
    let gone = |rests: &[&[Step]]| rests.iter().any(|r| r.is_empty());
    let changed = |part: &Expr, rests: &[&[Step]]| delete(part, rests);
    match e.kind() {
        ExprKind::Normal { head, args } => {
            let mut new_head = head.clone();
            let mut keep = vec![true; args.len()];
            let mut new_args = args.to_vec();
            for (step, rests) in &groups {
                match *step {
                    Step::Head if gone(rests) => new_head = Expr::symbol(system::Sequence),
                    Step::Head => new_head = changed(head, rests),
                    Step::Arg(i) if gone(rests) => keep[i] = false,
                    Step::Arg(i) => new_args[i] = changed(&args[i], rests),
                    Step::Value(_) => {}
                }
            }
            let new_args = new_args
                .into_iter()
                .zip(keep)
                .filter(|(_, k)| *k)
                .map(|(a, _)| a);
            Expr::normal(new_head, new_args.collect::<Vec<_>>())
        }
        ExprKind::Association(association) => {
            let rules = association.rules();
            let mut keep = vec![true; rules.len()];
            let mut new_rules = rules.to_vec();
            for (step, rests) in &groups {
                if let Step::Value(i) = *step {
                    if gone(rests) {
                        keep[i] = false;
                    } else {
                        let [key, value] = rules[i].args() else {
                            continue;
                        };
                        let head = rules[i].head().expect("a rule").clone();
                        new_rules[i] = Expr::normal(head, [key.clone(), changed(value, rests)]);
                    }
                }
            }
            let kept = new_rules
                .into_iter()
                .zip(keep)
                .filter(|(_, k)| *k)
                .map(|(r, _)| r);
            Expr::association(kept).expect("rules")
        }
        _ => e.clone(),
    }
}

/// `Infinity`, written or evaluated (`DirectedInfinity[1]`).
pub(crate) fn is_infinity(e: &Expr) -> bool {
    e.is_symbol(system::Infinity)
        || (e.has_head(system::DirectedInfinity) && e.args() == [Expr::from(1)])
}

/// A bound: an integer or `Infinity`.
fn bound(e: &Expr) -> Option<Bound> {
    if is_infinity(e) {
        return Some(Bound::Infinity);
    }
    let n = e.as_number()?.as_integer()?.to_i64()?;
    let magnitude = usize::try_from(n.unsigned_abs()).ok()?;
    Some(if n < 0 {
        Bound::Depth(magnitude)
    } else {
        Bound::Level(magnitude)
    })
}

#[cfg(test)]
mod tests;
