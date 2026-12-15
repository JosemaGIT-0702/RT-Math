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

use rtm_core::{Expr, ExprKind, system};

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
    pub(crate) fn map<E>(
        &self,
        e: &Expr,
        f: &mut impl FnMut(&Expr) -> Result<Option<Expr>, E>,
    ) -> Result<Option<Expr>, E> {
        Ok(self.walk(e, 0, f)?.0)
    }

    /// [`map`](Self::map) for the part `e` at `level`: the new part, if
    /// it changed, and the depth of `e`.
    fn walk<E>(
        &self,
        e: &Expr,
        level: usize,
        f: &mut impl FnMut(&Expr) -> Result<Option<Expr>, E>,
    ) -> Result<(Option<Expr>, usize), E> {
        let mut depth = 1;
        let mut changed = None;
        if self.deeper(level) || self.uses_depth() {
            match e.kind() {
                ExprKind::Normal { head, args } => {
                    let new_head = if self.heads {
                        self.walk(head, level + 1, f)?.0
                    } else {
                        None
                    };
                    let mut new_args: Option<Vec<Expr>> = None;
                    for (i, arg) in args.iter().enumerate() {
                        let (new, d) = self.walk(arg, level + 1, f)?;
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
                        let (new, d) = self.walk(value, level + 1, f)?;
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
}

/// A bound: an integer or `Infinity`.
fn bound(e: &Expr) -> Option<Bound> {
    if e.is_symbol(system::Infinity) {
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
