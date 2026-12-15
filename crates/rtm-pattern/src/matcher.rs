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
//! - The arguments of an `Orderless` head match in any order (see
//!   [`Matcher::orderless`]), and those of a `Flat` head can take runs of
//!   its arguments (see [`Matcher::flat`]). A `OneIdentity` head with
//!   `Optional` arguments can match its pattern's one present argument
//!   against the whole expression (see [`Matcher::one_identity`]).

use core::ops::ControlFlow::{self, Break, Continue};

use rtm_core::{Attribute, Attributes, Expr, ExprKind, SymbolId, system};

use crate::pattern::{Blank, Default, Item, Len, Node, Order, Pattern, is_optional, part_call};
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
    /// Elements that are not a run of arguments of one expression: some of
    /// the arguments of an `Orderless` call.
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
/// `unordered` when they are some of the arguments of an `Orderless` call,
/// which a `PatternSequence` then matches in any order.
#[derive(Clone, Copy)]
struct Span<'a> {
    items: &'a [Expr],
    owner: Option<&'a Expr>,
    start: usize,
    unordered: bool,
}

impl<'a> Span<'a> {
    /// The one expression `e`.
    fn one(e: &'a Expr) -> Span<'a> {
        Span {
            items: core::slice::from_ref(e),
            owner: None,
            start: 0,
            unordered: false,
        }
    }

    /// The arguments of `e`.
    fn args(e: &'a Expr) -> Span<'a> {
        Span {
            items: e.args(),
            owner: Some(e),
            start: 0,
            unordered: false,
        }
    }

    /// No element.
    fn empty() -> Span<'a> {
        Span {
            items: &[],
            owner: None,
            start: 0,
            unordered: false,
        }
    }

    /// Elements chosen among the arguments of an `Orderless` call.
    fn chosen(items: &'a [Expr]) -> Span<'a> {
        Span {
            items,
            owner: None,
            start: 0,
            unordered: true,
        }
    }

    /// Elements `from..to` of the span.
    #[inline]
    fn sub(self, from: usize, to: usize) -> Span<'a> {
        Span {
            items: &self.items[from..to],
            owner: self.owner,
            start: self.start + from,
            unordered: self.unordered,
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
    /// No names.
    const NONE: Bindings<'static> = Bindings {
        names: &[],
        values: &[],
        visible: None,
    };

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

    /// The attributes of the symbol `head`, for a call pattern with that
    /// literal head: `Orderless` makes its arguments match in any order.
    /// Asked when matching, as in Mathematica, so that attributes given
    /// after a definition was made count. None by default.
    fn attributes(&mut self, head: SymbolId) -> Attributes {
        let _ = head;
        Attributes::EMPTY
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

impl Pattern {
    /// Calls `f` with each match of the pattern against a part of `expr`,
    /// as [`for_each_match`](Self::for_each_match) does with the whole:
    /// when the pattern is a call of a `Flat` head `f` (see
    /// [`part_head`](Self::part_head)) and `expr` a call `f[...]`, a part
    /// is some of its arguments, fewer than all, matched as a call of `f`
    /// of its own. As in Mathematica (checked against `ReplaceAll`), the
    /// parts are tried the longest first, down to none, and of one length
    /// the earliest first: runs of consecutive arguments, or for an
    /// `Orderless` head their combinations in order (`{a, b}`, `{a, c}`,
    /// `{b, c}`). So `fl[a, b]` matches the part `a, b` of `fl[a, b, c]`,
    /// and [`Part::replaced`] puts a value in its place. Mathematica does
    /// this in `ReplaceAll`, `ReplaceRepeated` and definitions, after the
    /// whole failed, and nowhere else.
    ///
    /// Matching stops at the host's step limit as one search: a pattern
    /// that fails tries every combination of the arguments of an
    /// `Orderless` head.
    ///
    /// # Errors
    ///
    /// The host's error, if it stopped matching.
    pub fn for_each_part_match<H: Host, B>(
        &self,
        expr: &Expr,
        host: &mut H,
        mut f: impl FnMut(Part<'_>, &Bindings<'_>) -> ControlFlow<B>,
    ) -> Result<ControlFlow<B>, H::Error> {
        let Some(id) = self.part_head() else {
            return Ok(Continue(()));
        };
        let (Some(head), args) = (expr.head(), expr.args()) else {
            return Ok(Continue(()));
        };
        if !head.is_symbol(id) || args.is_empty() {
            return Ok(Continue(()));
        }
        let attributes = host.attributes(id);
        if !attributes.contains(Attribute::Flat) {
            return Ok(Continue(()));
        }
        let orderless = attributes.contains(Attribute::Orderless);
        let n = args.len();
        let call = part_call(&self.root).expect("a call pattern");
        // Which lengths the part can have.
        let (shortest, longest) = match call {
            Node::Literal(lit) => (lit.args().len(), lit.args().len()),
            Node::Call {
                args: items,
                optional,
                ..
            } => {
                let runs = Runs::new(items, head);
                let all = (0..items.len()).fold(Len::NONE, |all, i| all.then(runs.len(i)));
                if *optional && attributes.contains(Attribute::OneIdentity) {
                    // The whole part can match one argument.
                    (0, usize::MAX)
                } else {
                    (all.min, all.max)
                }
            }
            _ => unreachable!("a call pattern"),
        };
        let longest = longest.min(n - 1);
        if shortest > longest {
            return Ok(Continue(()));
        }
        if let Node::Literal(lit) = &self.root {
            return Ok(literal_part(expr, lit.args(), orderless, |part| {
                f(part, &Bindings::NONE)
            }));
        }
        let names = self.names();
        let mut values = Vec::with_capacity(names.len());
        values.resize_with(names.len(), || None);
        let mut m = Matcher {
            values,
            names,
            host,
            relaxed: 0,
        };
        let mut taken: Vec<usize> = Vec::with_capacity(longest);
        for len in (shortest..=longest).rev() {
            let flow = if orderless {
                // The combinations of `len` arguments, in order.
                taken.clear();
                taken.extend(0..len);
                loop {
                    let sub = Expr::normal(head.clone(), taken.iter().map(|&i| args[i].clone()));
                    let part = Part {
                        expr,
                        start: 0,
                        taken: &taken,
                        orderless,
                    };
                    if let Break(b) = m.part(&self.root, &sub, part, &mut f) {
                        break Break(b);
                    }
                    let Some(at) = (0..len).rev().find(|&at| taken[at] < n - len + at) else {
                        break Continue(());
                    };
                    taken[at] += 1;
                    for after in at + 1..len {
                        taken[after] = taken[after - 1] + 1;
                    }
                }
            } else {
                // The runs of `len` arguments; the empty one only once.
                let starts = if len == 0 { 0 } else { n - len };
                (0..=starts).try_for_each(|start| {
                    taken.clear();
                    taken.extend(start..start + len);
                    let sub = Expr::normal(head.clone(), args[start..start + len].iter().cloned());
                    let part = Part {
                        expr,
                        start,
                        taken: &taken,
                        orderless,
                    };
                    m.part(&self.root, &sub, part, &mut f)
                })
            };
            match flow {
                Break(Ok(b)) => return Ok(Break(b)),
                Break(Err(e)) => return Err(e),
                Continue(()) => {}
            }
        }
        Ok(Continue(()))
    }
}

/// [`Pattern::for_each_part_match`] for the literal call pattern with
/// arguments `literal`: the runs of `expr`'s arguments equal to them, or
/// for an `Orderless` head the first combination equal to them in some
/// order (the others give the same result).
fn literal_part<B>(
    expr: &Expr,
    literal: &[Expr],
    orderless: bool,
    mut f: impl FnMut(Part<'_>) -> ControlFlow<B>,
) -> ControlFlow<B> {
    let args = expr.args();
    let k = literal.len();
    if orderless {
        let mut used = vec![false; args.len()];
        for l in literal {
            match (0..args.len()).find(|&i| !used[i] && args[i] == *l) {
                Some(i) => used[i] = true,
                None => return Continue(()),
            }
        }
        let taken: Vec<usize> = (0..args.len()).filter(|&i| used[i]).collect();
        return f(Part {
            expr,
            start: 0,
            taken: &taken,
            orderless,
        });
    }
    let starts = if k == 0 { 0 } else { args.len() - k };
    for start in 0..=starts {
        if args[start..start + k] == *literal {
            let taken: Vec<usize> = (start..start + k).collect();
            f(Part {
                expr,
                start,
                taken: &taken,
                orderless,
            })?;
        }
    }
    Continue(())
}

/// Some arguments of a `Flat` call matched by a pattern: see
/// [`Pattern::for_each_part_match`].
#[derive(Debug, Clone, Copy)]
pub struct Part<'a> {
    expr: &'a Expr,
    /// Where the run starts, for a head that is not `Orderless`.
    start: usize,
    /// The positions of the arguments, ascending.
    taken: &'a [usize],
    orderless: bool,
}

impl Part<'_> {
    /// The positions (from 0) of the arguments in the part, ascending.
    pub fn taken(&self) -> &[usize] {
        self.taken
    }

    /// The call with the part replaced by `value`, as Mathematica does:
    /// in its place, or for an `Orderless` head after the other arguments
    /// (`fo[a, b, c] /. fo[a, c] -> x` gives `fo[b, x]`). An empty part
    /// is at the start.
    pub fn replaced(&self, value: Expr) -> Expr {
        let args = self.expr.args();
        let head = self.expr.head().expect("a call").clone();
        if self.orderless {
            let mut taken = self.taken.iter().peekable();
            let rest = args.iter().enumerate().filter_map(|(i, arg)| {
                if taken.peek() == Some(&&i) {
                    taken.next();
                    None
                } else {
                    Some(arg.clone())
                }
            });
            let rest: Vec<Expr> = rest.collect();
            return Expr::normal(head, rest.into_iter().chain([value]));
        }
        let end = self.start + self.taken.len();
        let before = args[..self.start].iter().cloned();
        let after = args[end..].iter().cloned();
        Expr::normal(head, before.chain([value]).chain(after))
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

    /// Matches the pattern `root` against `sub`, the arguments of `part`
    /// as a call of their own, calling `f` with each match.
    fn part<B>(
        &mut self,
        root: &Node,
        sub: &Expr,
        part: Part<'_>,
        f: &mut impl FnMut(Part<'_>, &Bindings<'_>) -> ControlFlow<B>,
    ) -> Flow<B, H::Error> {
        self.span(
            root,
            Span::one(sub),
            &mut |m| match f(part, &m.bindings()) {
                Break(b) => Break(Ok(b)),
                Continue(()) => Continue(()),
            },
        )
    }

    /// Goes on with the rest of the pattern, `next`, after a part matched.
    fn go<B>(&mut self, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        host(self.host.deeper())?;
        next(self)
    }

    /// Matches `p` against all of `s`, calling `next` for each way.
    ///
    /// It only dispatches: each construct has its own function, so that
    /// the frames of the recursion through nested patterns stay small, as
    /// the analysis' do. A debug build's frame holds the locals of every
    /// arm of a `match`, and a pattern as deep as the parser allows must
    /// match in a 2 MiB thread.
    fn span<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        host(self.host.step())?;
        match p {
            Node::Literal(_) => self.literal(p, s, next),
            Node::Blank { .. } => self.blank(p, s, next),
            Node::Named { .. } => self.named(p, s, next),
            Node::Call { .. } => self.call_pattern(p, s, next),
            Node::Alternatives { .. } => self.alternatives(p, s, next),
            Node::Except { .. } => self.except(p, s, next),
            Node::Sequence(items) if s.unordered => self.orderless(items, s.items, None, next),
            Node::Sequence(items) => self.seq(items, s, next),
            Node::Condition { .. } => self.condition(p, s, next),
            Node::PatternTest { .. } => self.pattern_test(p, s, next),
            Node::Optional { .. } => self.optional(p, s, next),
            Node::Repeated { .. } => self.repeated(p, s, next),
            // Their order is the sequence's business (`Item::order`).
            Node::Longest(p) | Node::Shortest(p) => self.span(p, s, next),
        }
    }

    /// `p..`, `p...`.
    fn repeated<B>(
        &mut self,
        p: &Node,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Node::Repeated {
            pattern,
            min,
            max,
            named,
            order,
        } = p
        else {
            unreachable!("a repeat")
        };
        let r = Repeat {
            pattern,
            min: *min,
            max: *max,
            named: *named,
            order: *order,
        };
        self.repeat(&r, s, 0, next)
    }

    /// An expression without patterns, compared with `==`.
    #[inline]
    fn literal<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        let Node::Literal(literal) = p else {
            unreachable!("a literal")
        };
        if matches!(s.items, [e] if e == literal) {
            self.go(&mut *next)
        } else {
            Continue(())
        }
    }

    /// `_h`, `__h`, `___h`.
    #[inline]
    fn blank<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        let Node::Blank { kind, head } = p else {
            unreachable!("a blank")
        };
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

    /// `x : p`.
    fn named<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        let Node::Named { slot, pattern } = p else {
            unreachable!("a name")
        };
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

    /// `head[args]` against the one element of `s`.
    fn call_pattern<B>(
        &mut self,
        p: &Node,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Node::Call {
            head,
            args,
            len,
            optional,
        } = p
        else {
            unreachable!("a call")
        };
        let len = *len;
        let [e] = s.items else {
            return Continue(());
        };
        if *optional
            && let Node::Literal(h) = &**head
            && let Some(id) = h.as_symbol()
        {
            let attributes = self.host.attributes(id);
            if attributes.contains(Attribute::OneIdentity) {
                return self.one_identity(attributes, h, args, e, next);
            }
        }
        if e.head().is_some() {
            return self.call(head, args, len, e, next);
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
            Some(e) => self.call(head, args, len, &e, next),
            None => Continue(()),
        }
    }

    /// `p1 | p2 | ...`.
    fn alternatives<B>(
        &mut self,
        p: &Node,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Node::Alternatives { alts, named } = p else {
            unreachable!("alternatives")
        };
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

    /// `Except[except]`, `Except[except, pattern]`.
    fn except<B>(&mut self, p: &Node, s: Span<'_>, next: Next<'_, 'p, H, B>) -> Flow<B, H::Error> {
        let Node::Except { except, pattern } = p else {
            unreachable!("an exception")
        };
        if s.items.len() != 1 || host(self.test(except, s))? {
            return Continue(());
        }
        match pattern {
            Some(pattern) => self.span(pattern, s, next),
            None => self.go(&mut *next),
        }
    }

    /// `pattern /; test`.
    fn condition<B>(
        &mut self,
        p: &Node,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Node::Condition {
            pattern,
            test,
            slots,
        } = p
        else {
            unreachable!("a condition")
        };
        self.span(pattern, s, &mut |m| {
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
        })
    }

    /// `pattern ? test`.
    fn pattern_test<B>(
        &mut self,
        p: &Node,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Node::PatternTest { pattern, test } = p else {
            unreachable!("a pattern test")
        };
        self.span(pattern, s, &mut |m| {
            if m.relaxed == 0 {
                for e in s.items {
                    if !host(m.host.test(test, e))? {
                        return Continue(());
                    }
                }
            }
            m.go(&mut *next)
        })
    }

    /// `pattern : default`, `Optional[pattern]`.
    fn optional<B>(
        &mut self,
        p: &Node,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Node::Optional { pattern, default } = p else {
            unreachable!("an optional element")
        };
        if !s.items.is_empty() {
            return self.span(pattern, s, next);
        }
        match default.as_ref() {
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
        if n < len.min {
            return Continue(());
        }
        // A literal head is checked first, which changes nothing but speed:
        // it has a single way to match. Only a literal symbol head takes
        // its attributes, as in Mathematica.
        if let Node::Literal(literal) = head {
            if h != literal {
                return Continue(());
            }
            if let Some(id) = literal.as_symbol() {
                let attributes = self.host.attributes(id);
                if attributes.contains(Attribute::Flat) || attributes.contains(Attribute::Orderless)
                {
                    return self.attributed(attributes, args, e, next);
                }
            }
        }
        if n > len.max {
            return Continue(());
        }
        if matches!(head, Node::Literal(_)) {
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
        self.first_item(first, rest, s, next)
    }

    /// Matches the item `first`, then the items `rest`, against all of `s`:
    /// each length of `first` that leaves the rest enough elements, in the
    /// item's order.
    fn first_item<B>(
        &mut self,
        first: &Item,
        rest: &[Item],
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let n = s.items.len();
        if first.rest.min > n {
            return Continue(());
        }
        let shortest = first.len.min.max(n.saturating_sub(first.rest.max));
        let longest = first.len.max.min(n - first.rest.min);
        let lengths = Lengths {
            shortest,
            longest,
            order: first.order,
        };
        for k in lengths.iter() {
            self.length(first, rest, s, k, next)?;
        }
        Continue(())
    }

    /// Matches `first` against the first `k` elements of `s` and `rest`
    /// against the others.
    #[inline]
    fn length<B>(
        &mut self,
        first: &Item,
        rest: &[Item],
        s: Span<'_>,
        k: usize,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let n = s.items.len();
        self.span(&first.node, s.sub(0, k), &mut |m| {
            // The last item: no frame of `seq` for each level of nesting.
            match (rest, k == n) {
                ([], true) => m.go(&mut *next),
                ([], false) => Continue(()),
                _ => m.seq(rest, s.sub(k, n), &mut *next),
            }
        })
    }

    /// Matches the arguments `args` of a call pattern against those of `e`,
    /// whose head has the `Flat` or `Orderless` attribute among
    /// `attributes`.
    #[inline(never)]
    fn attributed<B>(
        &mut self,
        attributes: Attributes,
        args: &[Item],
        e: &Expr,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let head = e.head().expect("a call");
        let flat = attributes.contains(Attribute::Flat).then_some(head);
        if attributes.contains(Attribute::Orderless) {
            return self.orderless(args, e.args(), flat, next);
        }
        self.flat(args, head, Span::args(e), next)
    }

    /// Matches the sequence of patterns `items`, the arguments of a call
    /// pattern with the `Flat` head `head`, against all of `s`. As in
    /// Mathematica for a head that also has `OneIdentity`, an argument
    /// that stands for one element through a blank (`x_`, `_h`, `x_ /;
    /// test`, `x_.`, …; see [`takes_runs`]) can take a run of elements: one
    /// element is itself, two or more are wrapped in the head (`fl[x_, y_]`
    /// on `fl[a, b, c]` gives `x = a, y = fl[b, c]`, then `x = fl[a, b],
    /// y = c`). Without `OneIdentity`, Mathematica first tries every run
    /// wrapped, one element too, and then again bare; RT-Math does not
    /// (RFC 0002, deviation 17). Lengths are tried in each item's order.
    #[inline(never)]
    fn flat<B>(
        &mut self,
        items: &[Item],
        head: &Expr,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let runs = Runs::new(items, head);
        let mut rest = vec![Len::NONE; items.len() + 1];
        for i in (0..items.len()).rev() {
            rest[i] = runs.len(i).then(rest[i + 1]);
        }
        self.flat_seq(&runs, &rest, 0, s, next)
    }

    /// Matches the items of `f` from the `i`th on against all of `s`;
    /// `rest[i]` is how many elements they can take together.
    fn flat_seq<B>(
        &mut self,
        f: &Runs<'_>,
        rest: &[Len],
        i: usize,
        s: Span<'_>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let n = s.items.len();
        let Some(item) = f.items.get(i) else {
            return if n == 0 {
                self.go(&mut *next)
            } else {
                Continue(())
            };
        };
        let (len, after) = (f.len(i), rest[i + 1]);
        if after.min > n {
            return Continue(());
        }
        let lengths = Lengths {
            shortest: len.min.max(n.saturating_sub(after.max)),
            longest: len.max.min(n - after.min),
            order: item.order,
        };
        for k in lengths.iter() {
            let more = &mut |m: &mut Self| m.flat_seq(f, rest, i + 1, s.sub(k, n), &mut *next);
            if f.runs[i] && k >= 2 {
                let run = f.wrap(&s.items[..k]);
                self.span(&item.node, Span::one(&run), more)?;
            } else {
                self.span(&item.node, s.sub(0, k), more)?;
            }
        }
        Continue(())
    }

    /// Matches the sequence of patterns `items` against all of `elements`,
    /// the arguments of an `Orderless` call, in any order. As in
    /// Mathematica (checked against `ReplaceList`):
    ///
    /// - The lengths of the items are chosen first, in the order written,
    ///   each in its own order (shortest first by default).
    /// - The elements are then given out: first to the items that match one
    ///   element (`x_`, `_h`, `g[...]`, a literal, also `x_ : 0` when
    ///   present), then to the others, in the order written. Each takes a combination of the elements left,
    ///   in their order: `o[x__, y__]` on `o[a, b, c]` gives `x` the values
    ///   `{a}`, `{b}`, `{c}`, `{a, b}`, `{a, c}`, `{b, c}`.
    /// - Equal elements are different choices, so a match can come more
    ///   than once.
    /// - A `PatternSequence` matches the elements it was given in the same
    ///   way: `o[z_, PatternSequence[x_, y_]]` gives `x` and `y` in both
    ///   orders.
    /// - When the head is also `Flat` (`flat` is the head), the arguments
    ///   that take runs (see [`flat`](Self::flat)) take any number of
    ///   elements, wrapped in the head when two or more, and are given
    ///   their elements in the order written, with the other variable
    ///   ones.
    ///
    /// Out of line, so as not to grow the frames of the recursion through
    /// [`span`](Self::span) and [`call`](Self::call).
    #[inline(never)]
    fn orderless<B>(
        &mut self,
        items: &[Item],
        elements: &[Expr],
        flat: Option<&Expr>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        self.unordered(items, elements, flat, None, next)
    }

    /// [`orderless`](Self::orderless), and with `whole` for a `OneIdentity`
    /// head (see [`one_identity`](Self::one_identity)).
    fn unordered<B>(
        &mut self,
        items: &[Item],
        elements: &[Expr],
        flat: Option<&Expr>,
        whole: Option<&Whole<'_>>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let n = elements.len();
        let runs = match flat {
            Some(head) => Runs::new(items, head),
            None => Runs::none(items),
        };
        let all = (0..items.len()).fold(Len::NONE, |all, i| all.then(runs.len(i)));
        if whole.is_none() && (n < all.min || n > all.max) {
            return Continue(());
        }
        let fixed = |i: usize| runs.fixed(i);
        let early = |i: usize| first(&items[i].node) && !runs.runs[i];
        let mut plan: Vec<usize> = (0..items.len()).filter(|&i| early(i)).collect();
        plan.extend((0..items.len()).filter(|&i| !early(i)));
        let singles = (0..items.len()).filter(|&i| fixed(i)).count();
        // What the variable items from each one on can take together.
        let mut rest = vec![Len::NONE; items.len() + 1];
        for i in (0..items.len()).rev() {
            rest[i] = if fixed(i) {
                rest[i + 1]
            } else {
                runs.len(i).then(rest[i + 1])
            };
        }
        let unordered = Unordered {
            runs: &runs,
            elements,
            plan: &plan,
            rest: &rest,
        };
        let mut lens: Vec<usize> = items.iter().map(|_| 1).collect();
        match whole {
            None => self.lengths(&unordered, 0, n - singles, &mut lens, next),
            Some(w) => {
                let left = n as isize - singles as isize;
                let fixed = Fixed { count: singles };
                self.whole_lengths(w, &unordered, fixed, 0, left, 0, &mut lens, next)
            }
        }
    }

    /// Chooses the lengths of the variable items of `u` from the `i`th on,
    /// which share `left` elements, then gives out the elements.
    fn lengths<B>(
        &mut self,
        u: &Unordered<'_>,
        i: usize,
        left: usize,
        lens: &mut Vec<usize>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Some(i) = (i..u.runs.items.len()).find(|&i| !u.runs.fixed(i)) else {
            if left != 0 {
                return Continue(());
            }
            let mut used = vec![false; u.elements.len()];
            return self.assign(u, 0, lens, &mut used, next);
        };
        let (len, rest) = (u.runs.len(i), u.rest[i + 1]);
        if left < rest.min {
            return Continue(());
        }
        let lengths = Lengths {
            shortest: len.min.max(left.saturating_sub(rest.max)),
            longest: len.max.min(left - rest.min),
            order: u.runs.items[i].order,
        };
        for k in lengths.iter() {
            lens[i] = k;
            self.lengths(u, i + 1, left - k, lens, next)?;
        }
        Continue(())
    }

    /// Gives the item `u.plan[step]`, and those after it in the plan, the
    /// number of elements `lens` says, among those not `used` yet.
    fn assign<B>(
        &mut self,
        u: &Unordered<'_>,
        step: usize,
        lens: &[usize],
        used: &mut Vec<bool>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Some(&i) = u.plan.get(step) else {
            return self.go(&mut *next);
        };
        let free: Vec<usize> = (0..u.elements.len()).filter(|&j| !used[j]).collect();
        let k = lens[i];
        if k > free.len() {
            return Continue(());
        }
        // The combinations of `k` free elements, in order: `pick` holds
        // positions in `free`.
        let mut pick: Vec<usize> = (0..k).collect();
        loop {
            let chosen: Vec<Expr> = pick.iter().map(|&p| u.elements[free[p]].clone()).collect();
            for &p in &pick {
                used[free[p]] = true;
            }
            let node = &u.runs.items[i].node;
            let more = &mut |m: &mut Self| m.assign(u, step + 1, lens, used, &mut *next);
            let flow = if u.runs.runs[i] && k >= 2 {
                let run = u.runs.wrap(&chosen);
                self.span(node, Span::one(&run), more)
            } else {
                self.span(node, Span::chosen(&chosen), more)
            };
            for &p in &pick {
                used[free[p]] = false;
            }
            flow?;
            // The next combination.
            let Some(at) = (0..k).rev().find(|&at| pick[at] < free.len() - k + at) else {
                return Continue(());
            };
            pick[at] += 1;
            for after in at + 1..k {
                pick[after] = pick[after - 1] + 1;
            }
        }
    }

    /// Matches the call pattern `head[args]`, where `head` has the
    /// `OneIdentity` attribute among `attributes` and an argument is an
    /// `Optional` element, against `e`. As in Mathematica (checked against
    /// `ReplaceList`), `head[x]` then counts as `x` for the pattern: a match
    /// in which only one argument of the pattern is present, the others
    /// taking their defaults, matches that argument against the whole of
    /// `e` rather than against its arguments, and `e` need not be a call of
    /// `head`. With `Default[di] = 0`, `di[x_, y_.]` matches `a` with `x = a,
    /// y = 0`, and `di[a]` with `x = di[a]`, not `a`. Without defaults,
    /// `OneIdentity` changes nothing.
    ///
    /// The matches come in the usual order, the one with the whole
    /// expression after those in which the argument is present and before
    /// those in which it is missing: `di[x_., y_., z_.]` on `di[a, b]` gives
    /// `{a, b, 0}`, `{a, 0, b}`, `{di[a, b], 0, 0}`, `{0, a, b}`, `{0, di[a,
    /// b], 0}`, `{0, 0, di[a, b]}`. An argument that is not `Optional`
    /// counts as present even when it takes no element (`x___`).
    #[inline(never)]
    fn one_identity<B>(
        &mut self,
        attributes: Attributes,
        head: &Expr,
        args: &[Item],
        e: &Expr,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let call = e.head() == Some(head);
        let whole = Whole::new(e, call, args);
        let flat = attributes.contains(Attribute::Flat).then_some(head);
        if call && attributes.contains(Attribute::Orderless) {
            return self.unordered(args, e.args(), flat, Some(&whole), next);
        }
        let (runs, s) = match (call, flat) {
            (true, Some(head)) => (Runs::new(args, head), Span::args(e)),
            (true, None) => (Runs::none(args), Span::args(e)),
            // Only the whole expression can match.
            (false, _) => (Runs::none(args), Span::empty()),
        };
        let mut rest = vec![Len::NONE; args.len() + 1];
        for i in (0..args.len()).rev() {
            rest[i] = runs.len(i).then(rest[i + 1]);
        }
        let ordered = Ordered {
            runs: &runs,
            rest: &rest,
        };
        self.whole_seq(&whole, &ordered, 0, s, 0, next)
    }

    /// Matches the items of `o` from the `i`th on against all of `s`, for a
    /// `OneIdentity` head: as [`flat_seq`](Self::flat_seq), with `present`
    /// items present so far, and the whole expression tried for item `i`
    /// when it can be the only one present.
    #[allow(clippy::too_many_arguments)]
    fn whole_seq<B>(
        &mut self,
        w: &Whole<'_>,
        o: &Ordered<'_>,
        i: usize,
        s: Span<'_>,
        present: usize,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let n = s.items.len();
        let f = o.runs;
        let Some(item) = f.items.get(i) else {
            // A match with one argument present is made with the whole.
            return if n == 0 && w.normal && present != 1 {
                self.go(&mut *next)
            } else {
                Continue(())
            };
        };
        let (len, after) = (f.len(i), o.rest[i + 1]);
        let lengths = Lengths {
            shortest: len.min.max(n.saturating_sub(after.max)),
            longest: len.max.min(n.saturating_sub(after.min)),
            order: item.order,
        };
        let optional = w.optional[i];
        let alone = present == 0 && w.missable[i + 1];
        let (mut whole_done, mut missing_done) = (!alone, !optional);
        for k in lengths.iter().filter(|&k| k <= n) {
            let missing = optional && k == 0;
            if missing && !whole_done {
                self.whole_at(w, f.items, i, i, next)?;
                whole_done = true;
            }
            missing_done |= missing;
            let present = present + usize::from(!missing);
            let more =
                &mut |m: &mut Self| m.whole_seq(w, o, i + 1, s.sub(k, n), present, &mut *next);
            if f.runs[i] && k >= 2 {
                let run = f.wrap(&s.items[..k]);
                self.span(&item.node, Span::one(&run), more)?;
            } else {
                self.span(&item.node, s.sub(0, k), more)?;
            }
        }
        if !whole_done {
            self.whole_at(w, f.items, i, i, next)?;
        }
        // Missing, even where the others cannot take the elements left, for
        // the matches with the whole that may follow.
        if !missing_done {
            self.span(&item.node, Span::empty(), &mut |m| {
                m.whole_seq(w, o, i + 1, s, present, &mut *next)
            })?;
        }
        Continue(())
    }

    /// Matches `items` from the `j`th on, item `at` against the whole
    /// expression of `w` and the others against no element: missing, with
    /// their defaults.
    fn whole_at<B>(
        &mut self,
        w: &Whole<'_>,
        items: &[Item],
        j: usize,
        at: usize,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let Some(item) = items.get(j) else {
            return self.go(&mut *next);
        };
        let s = if j == at {
            Span::one(w.expr)
        } else {
            Span::empty()
        };
        self.span(&item.node, s, &mut |m| {
            m.whole_at(w, items, j + 1, at, &mut *next)
        })
    }

    /// [`lengths`](Self::lengths) for a `OneIdentity` head (see
    /// [`one_identity`](Self::one_identity)): `left` may be negative, as
    /// matches with the whole expression need not fit, and `present` is
    /// how many variable items are present so far.
    #[allow(clippy::too_many_arguments)]
    fn whole_lengths<B>(
        &mut self,
        w: &Whole<'_>,
        u: &Unordered<'_>,
        fixed: Fixed,
        i: usize,
        left: isize,
        present: usize,
        lens: &mut Vec<usize>,
        next: Next<'_, 'p, H, B>,
    ) -> Flow<B, H::Error> {
        let items = u.runs.items;
        let Some(i) = (i..items.len()).find(|&i| !u.runs.fixed(i)) else {
            let all = fixed.count + present;
            if all == 1 && fixed.count == 1 {
                // The one item of a single element, with the whole.
                let at = (0..items.len())
                    .find(|&i| u.runs.fixed(i))
                    .expect("a fixed item");
                return self.whole_at(w, items, 0, at, next);
            }
            if all == 1 || !w.normal || left != 0 {
                return Continue(());
            }
            let mut used = vec![false; u.elements.len()];
            return self.assign(u, 0, lens, &mut used, next);
        };
        let (len, rest) = (u.runs.len(i), u.rest[i + 1]);
        let room = usize::try_from(left).unwrap_or(0);
        let lengths = Lengths {
            shortest: len.min.max(room.saturating_sub(rest.max)),
            longest: len.max.min(room.saturating_sub(rest.min)),
            order: items[i].order,
        };
        let optional = w.optional[i];
        let alone = fixed.count == 0 && present == 0 && w.missable[i + 1];
        let (mut whole_done, mut missing_done) = (!alone, !optional);
        for k in lengths.iter().filter(|&k| left >= 0 && k <= room) {
            let missing = optional && k == 0;
            if missing && !whole_done {
                self.whole_at(w, items, 0, i, next)?;
                whole_done = true;
            }
            missing_done |= missing;
            lens[i] = k;
            let present = present + usize::from(!missing);
            self.whole_lengths(w, u, fixed, i + 1, left - k as isize, present, lens, next)?;
        }
        if !whole_done {
            self.whole_at(w, items, 0, i, next)?;
        }
        if !missing_done {
            lens[i] = 0;
            self.whole_lengths(w, u, fixed, i + 1, left, present, lens, next)?;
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

/// The lengths `shortest..=longest` of an item, in the order `order`.
#[derive(Clone, Copy)]
struct Lengths {
    shortest: usize,
    longest: usize,
    order: Order,
}

impl Lengths {
    /// The lengths, in order. A plain iterator rather than chained
    /// adapters, whose debug-build frames the matcher's recursion would
    /// pay for at every level.
    fn iter(self) -> LengthIter {
        let Lengths {
            shortest,
            longest,
            order,
        } = self;
        let (next, missing) = match order {
            Order::Shortest | Order::Longest => (shortest, false),
            Order::Present => (shortest.max(1), shortest == 0),
        };
        LengthIter {
            next,
            last: longest,
            descending: order == Order::Longest,
            missing,
            done: next > longest,
        }
    }
}

/// The iterator of [`Lengths::iter`]: `next..=last` (backwards from `last`
/// when `descending`), then 0 when `missing`.
struct LengthIter {
    next: usize,
    last: usize,
    descending: bool,
    missing: bool,
    done: bool,
}

impl Iterator for LengthIter {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        if self.done {
            return core::mem::take(&mut self.missing).then_some(0);
        }
        let k = if self.descending {
            self.last
        } else {
            self.next
        };
        if self.next == self.last {
            self.done = true;
        } else if self.descending {
            self.last -= 1;
        } else {
            self.next += 1;
        }
        Some(k)
    }
}

/// The items of an `Orderless` call being matched against its arguments
/// (see [`Matcher::orderless`]).
struct Unordered<'u> {
    /// The items, and which of them take runs.
    runs: &'u Runs<'u>,
    elements: &'u [Expr],
    /// The order in which the items are given elements: single elements
    /// first.
    plan: &'u [usize],
    /// For each item, what the variable items from it on can take.
    rest: &'u [Len],
}

/// Whether an item of an `Orderless` call is given its element before the
/// items of other lengths: it matches one element, or is an `Optional` one
/// (`y_ : 0`, `Longest[y_.]`). `y : (_ | PatternSequence[])` is not.
fn first(node: &Node) -> bool {
    match node {
        Node::Optional { pattern, .. } => pattern.len() == Len::ONE,
        Node::Longest(p) | Node::Shortest(p) if matches!(**p, Node::Optional { .. }) => first(p),
        _ => node.len() == Len::ONE,
    }
}

/// A call pattern with a `OneIdentity` head and `Optional` arguments being
/// matched against `expr` (see [`Matcher::one_identity`]).
struct Whole<'w> {
    expr: &'w Expr,
    /// Whether `expr` is a call of the head, which its arguments can
    /// match; otherwise only `expr` itself can.
    normal: bool,
    /// Which items are `Optional`.
    optional: Vec<bool>,
    /// For each item, whether it and all after it are `Optional`.
    missable: Vec<bool>,
}

impl<'w> Whole<'w> {
    fn new(expr: &'w Expr, normal: bool, items: &[Item]) -> Whole<'w> {
        let optional: Vec<bool> = items.iter().map(|item| is_optional(&item.node)).collect();
        let mut missable = vec![true; items.len() + 1];
        for i in (0..items.len()).rev() {
            missable[i] = optional[i] && missable[i + 1];
        }
        Whole {
            expr,
            normal,
            optional,
            missable,
        }
    }
}

/// The items of an ordered call pattern for a `OneIdentity` head, and what
/// those from each one on can take together.
struct Ordered<'o> {
    runs: &'o Runs<'o>,
    rest: &'o [Len],
}

/// How many items of an `Orderless` call pattern take exactly one element.
#[derive(Clone, Copy)]
struct Fixed {
    count: usize,
}

/// The items of a call pattern, and which of them take runs of elements
/// because the head is `Flat` (see [`Matcher::flat`]).
struct Runs<'r> {
    items: &'r [Item],
    /// The `Flat` head runs are wrapped in; `None` when not `Flat`.
    head: Option<&'r Expr>,
    /// Which items take runs, as Mathematica has it: they are not fixed
    /// to one element when the order of matches is worked out.
    runs: Vec<bool>,
    /// Which of those can match a run of two elements or more: not
    /// `x_Integer`, which cannot match a call of the head. Only the
    /// lengths tried depend on it, so that it leaves out failures alone.
    wide: Vec<bool>,
}

impl<'r> Runs<'r> {
    /// The items of a call pattern with the `Flat` head `head`.
    fn new(items: &'r [Item], head: &'r Expr) -> Runs<'r> {
        Runs {
            items,
            head: Some(head),
            runs: items
                .iter()
                .map(|item| takes_runs(&item.node, None))
                .collect(),
            wide: items
                .iter()
                .map(|item| takes_runs(&item.node, Some(head)))
                .collect(),
        }
    }

    /// The items of a call pattern whose head is not `Flat`.
    fn none(items: &'r [Item]) -> Runs<'r> {
        Runs {
            items,
            head: None,
            runs: vec![false; items.len()],
            wide: vec![false; items.len()],
        }
    }

    /// Whether item `i` takes exactly one element, for the order of
    /// matches.
    fn fixed(&self, i: usize) -> bool {
        !self.runs[i] && self.items[i].len == Len::ONE
    }

    /// How many elements item `i` can take.
    fn len(&self, i: usize) -> Len {
        let len = self.items[i].len;
        if self.wide[i] {
            Len {
                min: len.min,
                max: usize::MAX,
            }
        } else {
            len
        }
    }

    /// The run `elements`, wrapped in the head.
    fn wrap(&self, elements: &[Expr]) -> Expr {
        Expr::normal(
            self.head.expect("a Flat head").clone(),
            elements.iter().cloned(),
        )
    }
}

/// Whether an argument of a call pattern with a `Flat` head can take a run
/// of elements: it stands for one element through a blank, as Mathematica
/// has it. Literals and calls take one element (`fl[fl[x_, y_], z_]`
/// does not match `fl[a, b, c]`, even held), and so do `Except[c]`, the
/// items of a `PatternSequence` and the repetitions of a repeat.
///
/// Given the `Flat` head `head`, a blank with another head, `x_Integer`,
/// is left out: a run of two elements or more is wrapped in `head`, which
/// it cannot match. Parts with a fixed number of arguments are then tried
/// only at that length, as Mathematica does (`fl[x_Integer, y_Integer]`
/// on 200 symbols takes it 0.1 ms).
fn takes_runs(node: &Node, head: Option<&Expr>) -> bool {
    match node {
        Node::Blank {
            kind: Blank::One,
            head: h,
        } => match (h, head) {
            (Some(h), Some(head)) => h == head,
            _ => true,
        },
        Node::Named { pattern, .. }
        | Node::Condition { pattern, .. }
        | Node::PatternTest { pattern, .. }
        | Node::Optional { pattern, .. }
        | Node::Longest(pattern)
        | Node::Shortest(pattern)
        | Node::Except {
            pattern: Some(pattern),
            ..
        } => takes_runs(pattern, head),
        Node::Alternatives { alts, .. } => {
            node.len() == Len::ONE && alts.iter().any(|alt| takes_runs(alt, head))
        }
        _ => false,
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
#[inline]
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
// Not `#[inline]`: inlined, it slows down the loop over the elements of
// a repeat such as `_Integer..` by a quarter.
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
