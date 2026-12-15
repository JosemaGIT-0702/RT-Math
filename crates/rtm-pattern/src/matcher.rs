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
//! - An `Optional` element is tried present first, then missing.
//! - `Longest` and `Shortest` change the order of lengths ([`Order`]).
//! - A repeat's first repetition takes as few elements as it can first;
//!   without names, only the first way of splitting that matches is used.

use core::ops::ControlFlow::{self, Break, Continue};

use rtm_core::{Expr, ExprKind, SymbolId, system};

use crate::pattern::{Blank, Default, Item, Len, Node, Order, Pattern};
use crate::template::Template;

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
    /// The slots that are visible, sorted; `None` for all.
    visible: Option<&'m [usize]>,
}

impl<'m> Bindings<'m> {
    /// The value of `name`: the elements it matched, one for `x_`, any
    /// number for `x__` or `x___`.
    ///
    /// `None` when `name` is not a name of the pattern, or when this match
    /// gave it no value: it is in an alternative that was not used (`y` in
    /// `x_ | y_` matching with `x_`), or inside `Except`. Mathematica
    /// replaces such a name with nothing, like an empty sequence. For a
    /// condition ([`Host::condition`]), also `None` for the names outside
    /// the condition's pattern.
    pub fn get(&self, name: SymbolId) -> Option<&'m [Expr]> {
        let slot = self.names.iter().position(|&n| n == name)?;
        self.value(slot)
    }

    /// The value of `name` as a [`Template`] needs it:
    /// `None` when the bindings do not show `name`, `Some(None)` when they
    /// show it without a value.
    pub(crate) fn lookup(&self, name: SymbolId) -> Option<Option<&'m [Expr]>> {
        let slot = self.names.iter().position(|&n| n == name)?;
        if self
            .visible
            .is_some_and(|v| v.binary_search(&slot).is_err())
        {
            return None;
        }
        Some(self.values[slot].as_ref().map(Value::as_slice))
    }

    fn value(&self, slot: usize) -> Option<&'m [Expr]> {
        if self
            .visible
            .is_some_and(|v| v.binary_search(&slot).is_err())
        {
            return None;
        }
        self.values[slot].as_ref().map(Value::as_slice)
    }

    /// Each name of the pattern, in the order of
    /// [`Pattern::names`], with its value as [`get`](Self::get) gives it.
    pub fn iter(&self) -> impl Iterator<Item = (SymbolId, Option<&'m [Expr]>)> + 'm {
        let this = *self;
        self.names
            .iter()
            .enumerate()
            .map(move |(slot, &name)| (name, this.value(slot)))
    }
}

/// What matching asks of the evaluator: evaluating conditions and pattern
/// tests, `Default` values, and whether to go on.
///
/// The evaluator (`rtm-eval`) implements it; [`NoEvaluation`] serves
/// matching without one. An error from any method stops matching, and
/// [`Pattern::for_each_match`] returns it.
pub trait Host {
    /// Why matching stopped: an abort, the step limit, an error in a
    /// condition.
    type Error;

    /// Whether the condition `test` of `p /; test` holds, once `p` has
    /// matched: `test.instantiate(bindings)` evaluates to `True` (anything
    /// else is false). As in Mathematica, `bindings` has only the names in
    /// `p`, and the other names stay as they are: in `f[x_, y_ /; x < y]`,
    /// `x` has no value for the condition, though it is bound before `y`.
    ///
    /// # Errors
    ///
    /// Whatever stops the evaluation.
    fn condition(&mut self, test: &Template, bindings: &Bindings<'_>) -> Result<bool, Self::Error>;

    /// Whether `test[e]` evaluates to `True`, for an element `e` matched by
    /// `p` in `p ? test`. `e` is evaluated as an argument of `test` would
    /// be, as in Mathematica: `Hold[1 + 1]` matches `Hold[_ ? (# == 2 &)]`.
    /// For a sequence, each element is tested in turn.
    ///
    /// # Errors
    ///
    /// Whatever stops the evaluation.
    fn test(&mut self, test: &Expr, e: &Expr) -> Result<bool, Self::Error>;

    /// The value of a missing `Optional[p]` (`x_.`) written as argument
    /// `position` (from 1) of a pattern `head[...]` with `count`
    /// arguments; `None` when `head` has no `Default`. Mathematica uses
    /// the first of `Default[head]`, `Default[head, position]` and
    /// `Default[head, position, count]` that is defined.
    ///
    /// # Errors
    ///
    /// Whatever stops the evaluation.
    fn default_value(
        &mut self,
        head: SymbolId,
        position: usize,
        count: usize,
    ) -> Result<Option<Expr>, Self::Error>;

    /// Called at each step of matching: each time the matcher tries a part
    /// of the pattern against some elements. The evaluator checks its abort
    /// flag and counts steps against its limit here.
    ///
    /// # Errors
    ///
    /// Stops matching.
    fn step(&mut self) -> Result<(), Self::Error>;

    /// Called each time the matcher goes on with the rest of the pattern
    /// after a part matched, which nests as deeply as the parts did: a
    /// host whose stack is limited checks it here and in
    /// [`step`](Self::step). Nothing by default.
    ///
    /// # Errors
    ///
    /// Stops matching.
    fn deeper(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// A [`Host`] that evaluates nothing, for matching without an evaluator: a
/// condition holds only when it is literally `True`, a pattern test never
/// holds, no head has a `Default`, and matching always goes on.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoEvaluation;

impl Host for NoEvaluation {
    type Error = core::convert::Infallible;

    fn condition(&mut self, test: &Template, _: &Bindings<'_>) -> Result<bool, Self::Error> {
        Ok(test.expr().is_symbol(system::True))
    }

    fn test(&mut self, _: &Expr, _: &Expr) -> Result<bool, Self::Error> {
        Ok(false)
    }

    fn default_value(
        &mut self,
        _: SymbolId,
        _: usize,
        _: usize,
    ) -> Result<Option<Expr>, Self::Error> {
        Ok(None)
    }

    fn step(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl Pattern {
    /// Whether the pattern matches `expr`.
    ///
    /// # Errors
    ///
    /// The host's error, if it stopped matching.
    pub fn matches<H: Host>(&self, expr: &Expr, host: &mut H) -> Result<bool, H::Error> {
        Ok(self.for_each_match(expr, host, |_| Break(()))?.is_break())
    }

    /// Calls `f` with each match of the pattern against `expr`, in
    /// Mathematica's order (see `ReplaceList`), until `f` returns
    /// [`Break`]; gives what `f` broke with, or [`Continue`] when every
    /// match was tried. `host` evaluates conditions and tests.
    ///
    /// The same values can come more than once, as in Mathematica:
    /// `f[y_ | y_]` matches `f[a]` twice.
    ///
    /// # Errors
    ///
    /// The host's error, if it stopped matching.
    pub fn for_each_match<H: Host, B>(
        &self,
        expr: &Expr,
        host: &mut H,
        mut f: impl FnMut(&Bindings<'_>) -> ControlFlow<B>,
    ) -> Result<ControlFlow<B>, H::Error> {
        let names = self.names();
        // Not `vec![None; n]`, whose clone-and-extend path costs even for
        // patterns without names, the usual case of a definition's.
        let mut values = Vec::with_capacity(names.len());
        values.resize_with(names.len(), || None);
        let mut m = Matcher {
            values,
            names,
            host,
            relaxed: 0,
        };
        let flow = m.span(
            &self.root,
            Span::one(expr),
            &mut |m| match f(&m.bindings()) {
                Break(b) => Break(Ok(b)),
                Continue(()) => Continue(()),
            },
        );
        match flow {
            Break(Ok(b)) => Ok(Break(b)),
            Break(Err(e)) => Err(e),
            Continue(()) => Ok(Continue(())),
        }
    }
}

/// The matcher's control flow: [`Break`] with `Ok` when the caller's
/// function broke, with `Err` when the host stopped matching.
type Flow<B, E> = ControlFlow<Result<B, E>>;

/// What to do after a part of the pattern matched: match the rest.
type Next<'k, 'p, H, B> = &'k mut dyn FnMut(&mut Matcher<'p, H>) -> Flow<B, <H as Host>::Error>;

/// A host result in the matcher's control flow: an error breaks.
fn host<T, B, E>(r: Result<T, E>) -> ControlFlow<Result<B, E>, T> {
    match r {
        Ok(t) => Continue(t),
        Err(e) => Break(Err(e)),
    }
}

struct Matcher<'p, H> {
    /// The value of each name slot, `None` while unbound.
    values: Vec<Option<Value>>,
    names: &'p [SymbolId],
    host: &'p mut H,
    /// Above 0 while a default value is matched: conditions and tests are
    /// then not checked, as in Mathematica.
    relaxed: u32,
}

impl<'p, H: Host> Matcher<'p, H> {
    fn bindings(&self) -> Bindings<'_> {
        Bindings {
            names: self.names,
            values: &self.values,
            visible: None,
        }
    }

    /// Goes on with the rest of the pattern, `next`, after a part matched.
    fn go<B>(&mut self, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        host(self.host.deeper())?;
        next(self)
    }

    /// Matches `p` against all of `s`, calling `next` for each way.
    fn span<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        host(self.host.step())?;
        match p {
            Node::Literal(literal) => {
                if matches!(s.items, [e] if e == literal) {
                    self.go(&mut *next)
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
                    self.go(&mut *next)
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
                self.span(pattern, s, &mut |m| m.bind(slot, s.value(), &mut *next))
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
                            m.go(&mut *next)
                        })?;
                        if matched {
                            break;
                        }
                    }
                }
                Continue(())
            }
            Node::Except { except, pattern } => {
                if s.items.len() != 1 || host(self.test(except, s))? {
                    return Continue(());
                }
                match pattern {
                    Some(p) => self.span(p, s, next),
                    None => self.go(&mut *next),
                }
            }
            Node::Sequence(items) => self.seq(items, s, next),
            Node::Condition {
                pattern,
                test,
                slots,
            } => self.span(pattern, s, &mut |m| {
                if m.relaxed == 0 {
                    // The fields are borrowed apart, as the host is mutable.
                    let bindings = Bindings {
                        names: m.names,
                        values: &m.values,
                        visible: Some(slots),
                    };
                    if !host(m.host.condition(test, &bindings))? {
                        return Continue(());
                    }
                }
                m.go(&mut *next)
            }),
            Node::PatternTest { pattern, test } => self.span(pattern, s, &mut |m| {
                if m.relaxed == 0 {
                    for e in s.items {
                        if !host(m.host.test(test, e))? {
                            return Continue(());
                        }
                    }
                }
                m.go(&mut *next)
            }),
            Node::Optional { pattern, default } => {
                if !s.items.is_empty() {
                    return self.span(pattern, s, next);
                }
                match default {
                    None => self.span(pattern, s, next),
                    Some(Default::Value(d)) => self.default(pattern, d, next),
                    Some(Default::Lookup {
                        head,
                        position,
                        count,
                    }) => match host(self.host.default_value(*head, *position, *count))? {
                        Some(d) => self.default(pattern, &d, next),
                        None => Continue(()),
                    },
                }
            }
            Node::Repeated {
                pattern,
                min,
                max,
                named,
                order,
            } => {
                let r = Repeat {
                    pattern,
                    min: *min,
                    max: *max,
                    named: *named,
                    order: *order,
                };
                self.repeat(&r, s, 0, next)
            }
            // Their order is the sequence's business (`Item::order`).
            Node::Longest(p) | Node::Shortest(p) => self.span(p, s, next),
        }
    }

    /// Gives `slot` the value `v` while `next` runs, or checks `v` against
    /// the value it has.
    fn bind<B>(&mut self, slot: usize, v: Value, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        match &self.values[slot] {
            Some(old) if old.as_slice() == v.as_slice() => self.go(&mut *next),
            Some(_) => Continue(()),
            None => {
                self.values[slot] = Some(v);
                let flow = self.go(&mut *next);
                self.values[slot] = None;
                flow
            }
        }
    }

    /// Matches the default value `d` of a missing `Optional` element
    /// against its pattern `p`, as Mathematica does: conditions and tests
    /// are not checked, and a name around the whole pattern takes the
    /// default whatever it is (`x_Integer : a` gives `x = a`). Inside,
    /// the default must have the pattern's shape: `Optional[g[x_], g[5]]`
    /// gives `x = 5`, and `Optional[g[x_], h[5]]` does not match. The
    /// default matches in one way at most.
    fn default<B>(&mut self, p: &Node, d: &Expr, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        match p {
            Node::Condition { pattern, .. } | Node::PatternTest { pattern, .. } => {
                self.default(pattern, d, next)
            }
            Node::Named { slot, .. } => self.bind(*slot, Value::One(d.clone()), next),
            // Only the first way counts: `Optional[x_ | y_, a]` gives
            // `x = a` alone.
            _ => {
                self.relaxed += 1;
                let mut first = true;
                let flow = self.span(p, Span::one(d), &mut |m| {
                    if !core::mem::take(&mut first) {
                        return Continue(());
                    }
                    m.relaxed -= 1;
                    let flow = m.go(&mut *next);
                    m.relaxed += 1;
                    flow
                });
                self.relaxed -= 1;
                flow
            }
        }
    }

    /// Whether `p` matches all of `s`, in at least one way. The names it
    /// binds keep no value.
    fn test(&mut self, p: &Node, s: Span<'_>) -> Result<bool, H::Error> {
        match self.span::<()>(p, s, &mut |_| Break(Ok(()))) {
            Break(Ok(())) => Ok(true),
            Break(Err(e)) => Err(e),
            Continue(()) => Ok(false),
        }
    }

    /// Matches the call pattern `head[args]`, which takes `len` arguments,
    /// against the normal expression `e`.
    fn call<B>(
        &mut self,
        head: &Node,
        args: &[Item],
        len: Len,
        e: &Expr,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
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
    fn seq<B>(
        &mut self,
        mut items: &[Item],
        mut s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        // Leading items with a single way to match one element are checked
        // in a loop, so long literal argument lists do not nest calls.
        while let Some((first, rest)) = items.split_first() {
            let Some(single) = single(&first.node, s.items.first()) else {
                break;
            };
            host(self.host.step())?;
            if !single {
                return Continue(());
            }
            items = rest;
            s = s.sub(1, s.items.len());
        }
        let Some((first, rest)) = items.split_first() else {
            return if s.items.is_empty() {
                self.go(&mut *next)
            } else {
                Continue(())
            };
        };
        let n = s.items.len();
        if first.rest.min > n {
            return Continue(());
        }
        // The lengths that leave the rest enough elements, in the item's
        // order.
        let shortest = first.len.min.max(n.saturating_sub(first.rest.max));
        let longest = first.len.max.min(n - first.rest.min);
        let mut length = |m: &mut Self, k: usize| {
            m.span(&first.node, s.sub(0, k), &mut |m| {
                m.seq(rest, s.sub(k, n), &mut *next)
            })
        };
        match first.order {
            Order::Shortest => {
                for k in shortest..=longest {
                    length(self, k)?;
                }
            }
            Order::Longest => {
                for k in (shortest..=longest).rev() {
                    length(self, k)?;
                }
            }
            Order::Present => {
                for k in shortest.max(1)..=longest {
                    length(self, k)?;
                }
                if shortest == 0 {
                    length(self, 0)?;
                }
            }
        }
        Continue(())
    }

    /// Matches `min` to `max` repetitions of `p` against all of `s`, `done`
    /// of them being matched already. Each repetition takes one element or
    /// more, the first ones as few as they can; a missing repetition can
    /// only match nothing at the end. Without names in `p`, only the first
    /// way to split `s` that matches is used, as in Mathematica: `(__)..`
    /// matches `f[a, b, c]` once.
    fn repeat<B>(
        &mut self,
        r: &Repeat<'_>,
        s: Span<'_>,
        done: usize,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let &Repeat {
            pattern: p,
            min,
            max,
            named,
            order,
        } = r;
        let n = s.items.len();
        if n == 0 {
            if done >= min {
                return self.go(&mut *next);
            }
            // One empty repetition stands for all that are missing:
            // `Repeated[___, {3}]` matches `f[]`.
            return self.span(p, s, next);
        }
        let len = p.len();
        if len.max.saturating_mul(max - done) < n {
            return Continue(());
        }
        // A pattern with a single way to match one element, such as `a..`
        // or `_Integer..`: a loop, so long repeats do not nest calls.
        if done == 0 && single(p, s.items.first()).is_some() {
            for e in s.items {
                host(self.host.step())?;
                if single(p, Some(e)) != Some(true) {
                    return Continue(());
                }
            }
            return if (min..=max).contains(&n) {
                self.go(&mut *next)
            } else {
                Continue(())
            };
        }
        // The length of the next repetition, in the repeat's order.
        let (shortest, longest) = (len.min.max(1), len.max.min(n));
        if shortest > longest {
            return Continue(());
        }
        for i in 0..=longest - shortest {
            let k = if order == Order::Longest {
                longest - i
            } else {
                shortest + i
            };
            let mut matched = false;
            self.span(p, s.sub(0, k), &mut |m| {
                m.repeat(r, s.sub(k, n), done + 1, &mut |m| {
                    matched = true;
                    m.go(&mut *next)
                })
            })?;
            if matched && !named {
                break;
            }
        }
        Continue(())
    }
}

/// A repeat being matched: the fields of `Node::Repeated`.
struct Repeat<'n> {
    pattern: &'n Node,
    min: usize,
    max: usize,
    named: bool,
    order: Order,
}

/// Whether `node`, which has a single way to match one element, matches
/// `e`; `None` when `node` is not such a pattern (a literal or `_h`).
fn single(node: &Node, e: Option<&Expr>) -> Option<bool> {
    match node {
        Node::Literal(l) => Some(e.is_some_and(|e| e == l)),
        Node::Blank {
            kind: Blank::One,
            head,
        } => Some(e.is_some_and(|e| head.as_ref().is_none_or(|h| has_head(e, h)))),
        _ => None,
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
