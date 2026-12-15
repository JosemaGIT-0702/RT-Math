// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Matching analyzed patterns against expressions.
//!
//! The matcher backtracks in continuation-passing style: matching a part of
//! the pattern calls a continuation, which matches the rest, once for each
//! way the part matches. A continuation that returns
//! [`ControlFlow::Continue`] asks for the next way, so every match is found,
//! in Mathematica's order:
//!
//! - In a sequence, each element takes as few elements as it can first
//!   (`f[x__, y__]` on `f[a, b, c]` gives `x = a` first), and its length is
//!   chosen before it is matched: in `f[x__ | y_, z___]`, both alternatives
//!   are tried with one element before either is tried with two.
//! - Arguments are matched before the head: in `g[x__, ___][y__, ___]`,
//!   `y` takes its next value only after `x` has taken all of its own.
//! - Alternatives are tried in order. When no pattern name appears in any
//!   of them, the first that matches is the only one tried, since the others
//!   could only give the same match again (`f[a | _, y___]` matches
//!   `f[a, b]` once).

use core::ops::ControlFlow::{self, Break, Continue};

use rtm_core::{Expr, ExprKind, SymbolId, system};

use crate::pattern::{Blank, Item, Len, Node, Pattern};

/// The value of a pattern name in a match: the elements it matched.
#[derive(Debug, Clone)]
enum Value {
    /// No element, as for `x___` matching nothing.
    Empty,
    /// One element.
    One(Expr),
    /// The arguments `start..end` of the normal expression `of`.
    Args { of: Expr, start: usize, end: usize },
    /// Elements that are not arguments of one expression. Never made
    /// today: every sequence of two or more elements is a run of arguments.
    Many(Box<[Expr]>),
}

impl Value {
    fn as_slice(&self) -> &[Expr] {
        match self {
            Value::Empty => &[],
            Value::One(e) => core::slice::from_ref(e),
            Value::Args { of, start, end } => &of.args()[*start..*end],
            Value::Many(es) => es,
        }
    }
}

/// The elements being matched against a part of the pattern: `items`,
/// which are the arguments `start..` of `owner` when there is one.
#[derive(Clone, Copy)]
struct Span<'a> {
    items: &'a [Expr],
    owner: Option<&'a Expr>,
    start: usize,
}

impl<'a> Span<'a> {
    /// The one expression `e`.
    fn one(e: &'a Expr) -> Span<'a> {
        Span {
            items: core::slice::from_ref(e),
            owner: None,
            start: 0,
        }
    }

    /// The arguments of `e`.
    fn args(e: &'a Expr) -> Span<'a> {
        Span {
            items: e.args(),
            owner: Some(e),
            start: 0,
        }
    }

    /// Elements `from..to` of the span.
    fn sub(self, from: usize, to: usize) -> Span<'a> {
        Span {
            items: &self.items[from..to],
            owner: self.owner,
            start: self.start + from,
        }
    }

    /// The span as the value of a name. A run of arguments shares the
    /// expression they belong to instead of copying them.
    fn value(self) -> Value {
        match (self.items, self.owner) {
            ([], _) => Value::Empty,
            ([e], _) => Value::One(e.clone()),
            (_, Some(of)) => Value::Args {
                of: of.clone(),
                start: self.start,
                end: self.start + self.items.len(),
            },
            (items, None) => Value::Many(items.into()),
        }
    }
}

/// The values of a pattern's names in one match.
#[derive(Debug, Clone, Copy)]
pub struct Bindings<'m> {
    names: &'m [SymbolId],
    values: &'m [Option<Value>],
}

impl<'m> Bindings<'m> {
    /// The value of `name`: the elements it matched, one for `x_`, any
    /// number for `x__` or `x___`.
    ///
    /// `None` when `name` is not a name of the pattern, or when this match
    /// gave it no value: it is in an alternative that was not used (`y` in
    /// `x_ | y_` matching with `x_`), or inside `Except`. Mathematica
    /// replaces such a name with nothing, like an empty sequence.
    pub fn get(&self, name: SymbolId) -> Option<&'m [Expr]> {
        let slot = self.names.iter().position(|&n| n == name)?;
        self.values[slot].as_ref().map(Value::as_slice)
    }

    /// Each name of the pattern, in the order of
    /// [`Pattern::names`], with its value as [`get`](Self::get) gives it.
    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, Option<&'m [Expr]>)> + 'm {
        let values = self.values;
        self.names
            .iter()
            .zip(values)
            .map(|(&name, value)| (name, value.as_ref().map(Value::as_slice)))
    }
}

impl Pattern {
    /// Whether the pattern matches `expr`.
    pub fn matches(&self, expr: &Expr) -> bool {
        self.for_each_match(expr, |_| Break(())).is_break()
    }

    /// Calls `f` with each match of the pattern against `expr`, in
    /// Mathematica's order (see `ReplaceList`), until `f` returns
    /// [`Break`]; gives what `f` broke with, or [`Continue`] when every
    /// match was tried.
    ///
    /// The same values can come more than once, as in Mathematica:
    /// `f[y_ | y_]` matches `f[a]` twice.
    pub fn for_each_match<B>(
        &self,
        expr: &Expr,
        mut f: impl FnMut(&Bindings<'_>) -> ControlFlow<B>,
    ) -> ControlFlow<B> {
        let names = self.names();
        let mut m = Matcher {
            values: vec![None; names.len()],
        };
        m.span(&self.root, Span::one(expr), &mut |m| {
            f(&Bindings {
                names,
                values: &m.values,
            })
        })
    }
}

/// What to do after a part of the pattern matched: match the rest.
type Next<'k, B> = &'k mut dyn FnMut(&mut Matcher) -> ControlFlow<B>;

struct Matcher {
    /// The value of each name slot, `None` while unbound.
    values: Vec<Option<Value>>,
}

impl Matcher {
    /// Matches `p` against all of `s`, calling `next` for each way.
    fn span<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, B>) -> ControlFlow<B> {
        match p {
            Node::Literal(literal) => {
                if matches!(s.items, [e] if e == literal) {
                    next(self)
                } else {
                    Continue(())
                }
            }
            Node::Blank { kind, head } => {
                let fits = match kind {
                    Blank::One => s.items.len() == 1,
                    Blank::Sequence => !s.items.is_empty(),
                    Blank::NullSequence => true,
                };
                let heads = head
                    .as_ref()
                    .is_none_or(|h| s.items.iter().all(|e| has_head(e, h)));
                if fits && heads {
                    next(self)
                } else {
                    Continue(())
                }
            }
            Node::Named { slot, pattern } => {
                let slot = *slot;
                // A name that has a value matches only that value.
                if self.values[slot]
                    .as_ref()
                    .is_some_and(|v| v.as_slice() != s.items)
                {
                    return Continue(());
                }
                self.span(pattern, s, &mut |m| match &m.values[slot] {
                    Some(v) if v.as_slice() == s.items => next(m),
                    Some(_) => Continue(()),
                    None => {
                        m.values[slot] = Some(s.value());
                        let flow = next(m);
                        m.values[slot] = None;
                        flow
                    }
                })
            }
            Node::Call { head, args, len } => {
                let [e] = s.items else {
                    return Continue(());
                };
                if e.head().is_some() {
                    return self.call(head, args, *len, e, next);
                }
                // An atom matches as its parts: `1/2` as `Rational[1, 2]`,
                // `1 + 2 I` as `Complex[1, 2]`, an association as
                // `Association[rules...]`. Mathematica does the same.
                let Some(atom) = atom_head(e) else {
                    return Continue(());
                };
                if let Node::Literal(h) = &**head
                    && !h.is_symbol(atom)
                {
                    return Continue(());
                }
                match parts(e) {
                    Some(e) => self.call(head, args, *len, &e, next),
                    None => Continue(()),
                }
            }
            Node::Alternatives { alts, named } => {
                for alt in alts {
                    if *named {
                        self.span(alt, s, next)?;
                    } else {
                        let mut matched = false;
                        self.span(alt, s, &mut |m| {
                            matched = true;
                            next(m)
                        })?;
                        if matched {
                            break;
                        }
                    }
                }
                Continue(())
            }
            Node::Except { except, pattern } => {
                if s.items.len() != 1 || self.test(except, s) {
                    return Continue(());
                }
                match pattern {
                    Some(p) => self.span(p, s, next),
                    None => next(self),
                }
            }
            Node::Sequence(items) => self.seq(items, s, next),
            // Phase 2 step 4c (Condition, PatternTest, Optional) and 4d
            // (Repeated, Longest, Shortest): they match nothing until then.
            Node::Condition { .. }
            | Node::PatternTest { .. }
            | Node::Optional { .. }
            | Node::Repeated { .. }
            | Node::Longest(_)
            | Node::Shortest(_) => Continue(()),
        }
    }

    /// Whether `p` matches all of `s`, in at least one way. The names it
    /// binds keep no value.
    fn test(&mut self, p: &Node, s: Span<'_>) -> bool {
        self.span(p, s, &mut |_| Break(())).is_break()
    }

    /// Matches the call pattern `head[args]`, which takes `len` arguments,
    /// against the normal expression `e`.
    fn call<B>(
        &mut self,
        head: &Node,
        args: &[Item],
        len: Len,
        e: &Expr,
        next: Next<'_, B>,
    ) -> ControlFlow<B> {
        let (Some(h), n) = (e.head(), e.args().len()) else {
            return Continue(());
        };
        if n < len.min || n > len.max {
            return Continue(());
        }
        // A literal head is checked first, which changes nothing but speed:
        // it has a single way to match.
        if let Node::Literal(literal) = head {
            if h != literal {
                return Continue(());
            }
            return self.seq(args, Span::args(e), next);
        }
        self.seq(args, Span::args(e), &mut |m| {
            m.span(head, Span::one(h), &mut *next)
        })
    }

    /// Matches the sequence of patterns `items` against all of `s`.
    fn seq<B>(&mut self, mut items: &[Item], mut s: Span<'_>, next: Next<'_, B>) -> ControlFlow<B> {
        // Leading items with a single way to match one element are checked
        // in a loop, so long literal argument lists do not nest calls.
        while let Some((first, rest)) = items.split_first() {
            let single = match &first.node {
                Node::Literal(l) => s.items.first().is_some_and(|e| e == l),
                Node::Blank {
                    kind: Blank::One,
                    head,
                } => s
                    .items
                    .first()
                    .is_some_and(|e| head.as_ref().is_none_or(|h| has_head(e, h))),
                _ => break,
            };
            if !single {
                return Continue(());
            }
            items = rest;
            s = s.sub(1, s.items.len());
        }
        let Some((first, rest)) = items.split_first() else {
            return if s.items.is_empty() {
                next(self)
            } else {
                Continue(())
            };
        };
        let n = s.items.len();
        if first.rest.min > n {
            return Continue(());
        }
        // The lengths that leave the rest enough elements, shortest first.
        let shortest = first.len.min.max(n.saturating_sub(first.rest.max));
        let longest = first.len.max.min(n - first.rest.min);
        for k in shortest..=longest {
            self.span(&first.node, s.sub(0, k), &mut |m| {
                m.seq(rest, s.sub(k, n), &mut *next)
            })?;
        }
        Continue(())
    }
}

/// Whether the head of `e` is `h`. Atoms have the heads Mathematica gives
/// them: `Integer`, `Rational`, `Real`, `Complex`, `String`, `Symbol`,
/// `Association`.
fn has_head(e: &Expr, h: &Expr) -> bool {
    match e.head() {
        Some(head) => head == h,
        None => atom_head(e).is_some_and(|id| h.is_symbol(id)),
    }
}

/// The head of an atom; `None` for a normal expression.
fn atom_head(e: &Expr) -> Option<SymbolId> {
    Some(match e.kind() {
        ExprKind::Symbol(_) => system::Symbol,
        ExprKind::String(_) => system::String,
        ExprKind::Association(_) => system::Association,
        ExprKind::Number(n) if n.is_complex() => system::Complex,
        ExprKind::Number(n) if n.as_integer().is_some() => system::Integer,
        ExprKind::Number(n) if n.as_rational().is_some() => system::Rational,
        ExprKind::Number(_) => system::Real,
        ExprKind::Normal { .. } => return None,
    })
}

/// The atom `e` as a normal expression of its parts, for the atoms that
/// have parts: rationals, complex numbers and associations.
fn parts(e: &Expr) -> Option<Expr> {
    match e.kind() {
        ExprKind::Association(a) => {
            Some(Expr::normal(system::Association, a.rules().iter().cloned()))
        }
        ExprKind::Number(n) if n.is_complex() => Some(Expr::normal(
            system::Complex,
            [Expr::from(n.re()), Expr::from(n.im())],
        )),
        ExprKind::Number(n) => n.as_rational().map(|r| {
            Expr::normal(
                system::Rational,
                [Expr::from(r.numer().clone()), Expr::from(r.denom().clone())],
            )
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
