// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The order of a symbol's pattern definitions (RFC 0007, "Order of
//! definitions"), and when two left sides are the same.
//!
//! `p` is **more specific** than `q` when everything `p` matches is
//! matched by `q`, and not the other way round. "Everything `p` matches is
//! matched by `q`" (`p ⊆ q`) holds only when these rules show it; when they
//! cannot, the definitions are not comparable and keep the order they were
//! entered in:
//!
//! - a literal part is in `q` when `q` matches it (conditions and tests in
//!   `q` count as failing);
//! - `p /; c` and `p ? t` are in `q` when `p` is;
//! - `p1 | p2` is in `q` when each alternative is, and `p` is in
//!   `q1 | q2` when it is in one of them;
//! - every single element is in `_`; one with head `h` (`_h`, `h[…]`, a
//!   literal with that head) is in `_h`;
//! - two calls compare head and arguments; argument sequences are aligned,
//!   `__`, `___`, `x_:d` and `p..` of `q` taking a run of `p`'s elements of
//!   a length they allow, each element in theirs (`f[x_, y_]` is in
//!   `f[x__]`);
//! - otherwise, `p` is in `q` when they are the same pattern up to names;
//! - a name `q` repeats (`f[x_, x_]`) makes `p` in `q` only when `p` is the
//!   same pattern and repeats its names at least where `q` does.
//!
//! The order this gives was checked against Mathematica's `DownValues`.
//!
//! The comparisons recurse through the left sides, so they take the
//! evaluator's stack check, `room`, and give [`TooDeep`] when it fails.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};

use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_pattern::{Bindings, Host, Pattern, Template};

use super::TooDeep;

/// The stack check of a comparison. Once it fails, every step of the
/// comparison answers at once, and the answer is thrown away.
struct Room<'r> {
    check: &'r dyn Fn() -> bool,
    out: Cell<bool>,
}

impl Room<'_> {
    /// Whether there is no room to go one level deeper.
    fn out(&self) -> bool {
        if !self.out.get() && !(self.check)() {
            self.out.set(true);
        }
        self.out.get()
    }
}

/// `compare` run with the stack check `room`.
fn guarded<T>(room: &dyn Fn() -> bool, compare: impl FnOnce(&Room<'_>) -> T) -> Result<T, TooDeep> {
    let room = Room {
        check: room,
        out: Cell::new(false),
    };
    let answer = compare(&room);
    if room.out.get() {
        Err(TooDeep)
    } else {
        Ok(answer)
    }
}

/// What the comparisons need to know of a left side on its own, worked
/// out once for each definition rather than for each comparison.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Shape {
    /// Whether it uses a name more than once (`f[x_, x_]`).
    repeats: bool,
    /// The names that matter for sameness (see [`same_lhs`]).
    significant: Vec<SymbolId>,
    /// A hash of the left side up to what [`same_lhs`] leaves out: left
    /// sides it finds the same have the same key, so a different key
    /// settles the comparison at once.
    key: u64,
}

impl Shape {
    /// The shape of the left side `lhs`.
    pub(crate) fn of(lhs: &Expr, room: &dyn Fn() -> bool) -> Result<Shape, TooDeep> {
        guarded(room, |room| {
            let significant = significant(lhs, room);
            let mut key = Key {
                hasher: DefaultHasher::new(),
                seen: Vec::new(),
            };
            key.add(lhs, &significant, room);
            Shape {
                repeats: !repeated_names(lhs, room).is_empty(),
                key: key.hasher.finish(),
                significant,
            }
        })
    }
}

/// The key of a left side being worked out ([`Shape::key`]): its parts in
/// the order [`Renaming::same`] compares them, each significant name as
/// the place it first appears, so that renaming them keeps the key.
struct Key {
    hasher: DefaultHasher,
    /// The significant names, in the order they first appear.
    seen: Vec<SymbolId>,
}

impl Key {
    fn add(&mut self, e: &Expr, significant: &[SymbolId], room: &Room<'_>) {
        let e = bare(e, significant);
        match e.kind() {
            ExprKind::Normal { head, args } => {
                if room.out() {
                    return;
                }
                self.hasher.write_u8(0);
                self.hasher.write_usize(args.len());
                self.add(head, significant, room);
                for a in args {
                    self.add(a, significant, room);
                }
            }
            ExprKind::Symbol(x) if significant.contains(&x) => {
                let first = match self.seen.iter().position(|&s| s == x) {
                    Some(i) => i,
                    None => {
                        self.seen.push(x);
                        self.seen.len() - 1
                    }
                };
                self.hasher.write_u8(1);
                self.hasher.write_usize(first);
            }
            _ => {
                self.hasher.write_u8(2);
                self.hasher.write_u64(e.structural_hash());
            }
        }
    }
}

/// Whether a definition with left side `p` goes before one with `q`, each
/// given with its shape.
pub(crate) fn more_specific(
    p: (&Expr, &Shape),
    q: (&Expr, &Shape),
    room: &dyn Fn() -> bool,
) -> Result<bool, TooDeep> {
    guarded(room, |room| {
        within(p.0, q.0, q.1, room) && !within(q.0, p.0, p.1, room)
    })
}

/// Whether everything `p` matches is matched by `q`, of shape `shape`, as
/// far as the rules show.
fn within(p: &Expr, q: &Expr, shape: &Shape, room: &Room<'_>) -> bool {
    if !shape.repeats {
        return one(p, q, room);
    }
    // `q` asks for equal parts: only the same pattern can be shown to.
    same_up_to_names(p, q, room) && repeats_at_least(p, q, room)
}

/// Whether the single element `p` is within the single element `q`.
fn one(p: &Expr, q: &Expr, room: &Room<'_>) -> bool {
    if room.out() {
        return false;
    }
    let (p, q) = (unwrap(p), unwrap(q));
    // Two calls are compared part by part below, which finds them within
    // each other whenever they are the same up to names: the shortcut would
    // only walk them once more, at every level.
    let calls = p.contains_pattern()
        && !p.is_atom()
        && !q.is_atom()
        && construct(p).is_none()
        && construct(q).is_none();
    if !calls && same_up_to_names(p, q, room) {
        return true;
    }
    if !p.contains_pattern() {
        return matches_literal(q, p, room);
    }
    match construct(p) {
        Some(system::Condition | system::PatternTest) if p.args().len() == 2 => {
            return one(&p.args()[0], q, room);
        }
        Some(system::Alternatives) => return p.args().iter().all(|a| one(a, q, room)),
        _ => {}
    }
    match construct(q) {
        Some(system::Alternatives) => q.args().iter().any(|b| one(p, b, room)),
        Some(system::Blank) => match q.args() {
            [] => is_single(p, room),
            [h] => has_head(p, h, room),
            _ => false,
        },
        Some(_) => false,
        None => {
            // Two calls.
            construct(p).is_none()
                && !p.is_atom()
                && !q.is_atom()
                && one(p.head().expect("a call"), q.head().expect("a call"), room)
                && sequence(p.args(), q.args(), room)
        }
    }
}

/// Whether the single element `p` has head `h` whatever it matches.
fn has_head(p: &Expr, h: &Expr, room: &Room<'_>) -> bool {
    if room.out() {
        return false;
    }
    match construct(p) {
        Some(system::Blank) => p.args().first() == Some(h),
        Some(system::Condition | system::PatternTest) if p.args().len() == 2 => {
            has_head(unwrap(&p.args()[0]), h, room)
        }
        Some(system::Alternatives) => p.args().iter().all(|a| has_head(unwrap(a), h, room)),
        Some(_) => false,
        None => match p.head() {
            Some(head) => !head.contains_pattern() && head == h,
            None => atom_head(p).is_some_and(|id| h.is_symbol(id)),
        },
    }
}

/// Whether `p` stands for exactly one element.
fn is_single(p: &Expr, room: &Room<'_>) -> bool {
    matches!(item(p, room), Item::One(_))
}

/// Whether the pattern `q` matches the literal expression `p`, evaluating
/// nothing.
fn matches_literal(q: &Expr, p: &Expr, room: &Room<'_>) -> bool {
    match Pattern::guarded(q, room.check) {
        Ok(q) => q.matches(p, &mut Literal(room)) == Ok(true),
        Err(_) => {
            room.out();
            false
        }
    }
}

/// A [`Host`] that evaluates nothing, as [`rtm_pattern::NoEvaluation`],
/// and stops when out of room.
struct Literal<'a, 'r>(&'a Room<'r>);

impl Host for Literal<'_, '_> {
    type Error = TooDeep;

    fn condition(&mut self, test: &Template, _: &Bindings<'_>) -> Result<bool, TooDeep> {
        Ok(test.expr().is_symbol(system::True))
    }

    fn test(&mut self, _: &Expr, _: &Expr) -> Result<bool, TooDeep> {
        Ok(false)
    }

    fn default_value(&mut self, _: SymbolId, _: usize, _: usize) -> Result<Option<Expr>, TooDeep> {
        Ok(None)
    }

    fn step(&mut self) -> Result<(), TooDeep> {
        self.deeper()
    }

    fn deeper(&mut self) -> Result<(), TooDeep> {
        if self.0.out() { Err(TooDeep) } else { Ok(()) }
    }
}

/// An element of an argument sequence, for aligning sequences.
#[derive(Debug, Clone)]
enum Item<'e> {
    /// Exactly one element.
    One(&'e Expr),
    /// A run of `min..=max` elements, each within `each`.
    Run {
        written: &'e Expr,
        min: usize,
        max: usize,
        each: Expr,
    },
    /// Something whose length is not worked out: only the same pattern is
    /// within it.
    Opaque(&'e Expr),
}

impl<'e> Item<'e> {
    /// The item as written.
    fn written(&self) -> &'e Expr {
        match *self {
            Item::One(e) | Item::Opaque(e) | Item::Run { written: e, .. } => e,
        }
    }

    /// Its length range and the pattern of each of its elements; `None`
    /// when not worked out.
    fn run(&self) -> Option<(usize, usize, Expr)> {
        match self {
            Item::One(e) => Some((1, 1, (*e).clone())),
            Item::Run { min, max, each, .. } => Some((*min, *max, each.clone())),
            Item::Opaque(_) => None,
        }
    }
}

/// `e` as an element of an argument sequence.
fn item<'e>(written: &'e Expr, room: &Room<'_>) -> Item<'e> {
    if room.out() {
        return Item::Opaque(written);
    }
    let e = unwrap(written);
    let args = e.args();
    let run = |min, max, each| Item::Run {
        written,
        min,
        max,
        each,
    };
    let single = |p: &Expr| match item(p, room) {
        Item::One(each) => Some(each.clone()),
        _ => None,
    };
    let kind = construct(e);
    match (kind, args) {
        // `__`, `___h`: elements of `_`, `_h`.
        (Some(system::BlankSequence | system::BlankNullSequence), [] | [_]) => {
            let min = usize::from(kind == Some(system::BlankSequence));
            run(
                min,
                usize::MAX,
                Expr::normal(system::Blank, args.iter().cloned()),
            )
        }
        (Some(system::Optional), [p] | [p, _]) => match single(p) {
            Some(each) => run(0, 1, each),
            None => Item::Opaque(written),
        },
        (Some(system::Repeated | system::RepeatedNull), [p]) => match single(p) {
            Some(each) => {
                let min = usize::from(kind == Some(system::Repeated));
                run(min, usize::MAX, each)
            }
            None => Item::Opaque(written),
        },
        (Some(system::Condition | system::PatternTest), [p, _]) => match item(p, room) {
            Item::One(_) => Item::One(e),
            _ => Item::Opaque(written),
        },
        (Some(system::Alternatives), _)
            if args.iter().all(|a| matches!(item(a, room), Item::One(_))) =>
        {
            Item::One(e)
        }
        (
            Some(
                system::BlankSequence
                | system::BlankNullSequence
                | system::Optional
                | system::Repeated
                | system::RepeatedNull
                | system::Condition
                | system::PatternTest
                | system::Alternatives
                | system::PatternSequence
                | system::OrderlessPatternSequence
                | system::KeyValuePattern,
            ),
            _,
        ) => Item::Opaque(written),
        _ => Item::One(e),
    }
}

/// The items of an argument sequence, `PatternSequence`s spread out.
fn items<'e>(es: &'e [Expr], room: &Room<'_>) -> Vec<Item<'e>> {
    if room.out() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(es.len());
    for e in es {
        let bare = unwrap(e);
        if construct(bare) == Some(system::PatternSequence) {
            out.extend(items(bare.args(), room));
        } else {
            out.push(item(e, room));
        }
    }
    out
}

/// Whether every sequence the arguments `ps` match is matched by `qs`.
fn sequence(ps: &[Expr], qs: &[Expr], room: &Room<'_>) -> bool {
    // Single elements only, the usual case: the arguments in pairs, without
    // lining up runs.
    let single = |es: &[Expr]| es.iter().all(|e| is_single(e, room));
    if single(ps) && single(qs) {
        return ps.len() == qs.len() && ps.iter().zip(qs).all(|(p, q)| one(p, q, room));
    }
    let (ps, qs) = (items(ps, room), items(qs, room));
    let mut memo = Memo {
        width: qs.len() + 1,
        known: vec![None; (ps.len() + 1) * (qs.len() + 1)],
    };
    aligned(&ps, &qs, 0, 0, &mut memo, room)
}

/// What [`aligned`] found for each pair of positions.
struct Memo {
    width: usize,
    known: Vec<Option<bool>>,
}

impl Memo {
    fn at(&mut self, i: usize, j: usize) -> &mut Option<bool> {
        &mut self.known[i * self.width + j]
    }
}

/// Whether `ps[i..]` is within `qs[j..]`.
fn aligned(
    ps: &[Item<'_>],
    qs: &[Item<'_>],
    i: usize,
    j: usize,
    memo: &mut Memo,
    room: &Room<'_>,
) -> bool {
    if room.out() {
        return false;
    }
    if let Some(known) = *memo.at(i, j) {
        return known;
    }
    let result = match qs.get(j) {
        None => i == ps.len(),
        Some(Item::One(q)) => {
            matches!(ps.get(i), Some(Item::One(p)) if one(p, q, room))
                && aligned(ps, qs, i + 1, j + 1, memo, room)
        }
        Some(Item::Opaque(q)) => {
            ps.get(i)
                .is_some_and(|p| same_up_to_names(p.written(), q, room))
                && aligned(ps, qs, i + 1, j + 1, memo, room)
        }
        Some(Item::Run { min, max, each, .. }) => {
            // A run of p's items, of a length q's item allows, each within
            // its element.
            let (min, max) = (*min, *max);
            let (mut lo, mut hi) = (0usize, 0usize);
            let mut k = i;
            loop {
                if lo >= min && hi <= max && aligned(ps, qs, k, j + 1, memo, room) {
                    break true;
                }
                let Some((pmin, pmax, p)) = ps.get(k).and_then(Item::run) else {
                    break false;
                };
                lo = lo.saturating_add(pmin);
                hi = hi.saturating_add(pmax);
                if lo > max || !one(&p, each, room) {
                    break false;
                }
                k += 1;
            }
        }
    };
    *memo.at(i, j) = Some(result);
    result
}

/// The pattern construct `e` is a call of, if any.
fn construct(e: &Expr) -> Option<SymbolId> {
    e.pattern_construct()
}

/// `e` without the wrappers that do not change what it matches: names,
/// `HoldPattern`, `Longest` and `Shortest`.
fn unwrap(mut e: &Expr) -> &Expr {
    loop {
        e = match (construct(e), e.args()) {
            (Some(system::Pattern), [_, p]) => p,
            (Some(system::HoldPattern | system::Longest | system::Shortest), [p]) => p,
            _ => return e,
        };
    }
}

/// The head of an atom; `None` for a normal expression.
pub(super) fn atom_head(e: &Expr) -> Option<SymbolId> {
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

/// Whether `a` and `b` are the same pattern when names are left out.
fn same_up_to_names(a: &Expr, b: &Expr, room: &Room<'_>) -> bool {
    let (a, b) = (strip_name(a), strip_name(b));
    if Expr::ptr_eq(a, b) {
        return true;
    }
    match (a.kind(), b.kind()) {
        (ExprKind::Normal { head: ha, args: xa }, ExprKind::Normal { head: hb, args: xb }) => {
            !room.out()
                && xa.len() == xb.len()
                && same_up_to_names(ha, hb, room)
                && xa.iter().zip(xb).all(|(x, y)| same_up_to_names(x, y, room))
        }
        _ => a == b,
    }
}

/// `e` without its name, if it is `Pattern[x, p]`.
fn strip_name(mut e: &Expr) -> &Expr {
    while let (Some(system::Pattern), [_, p]) = (construct(e), e.args()) {
        e = p;
    }
    e
}

/// The names `e` uses more than once.
fn repeated_names(e: &Expr, room: &Room<'_>) -> Vec<SymbolId> {
    let mut counts: HashMap<SymbolId, usize> = HashMap::new();
    visit_names(
        e,
        &mut |name, _| *counts.entry(name).or_default() += 1,
        &mut Vec::new(),
        room,
    );
    counts
        .into_iter()
        .filter_map(|(name, n)| (n > 1).then_some(name))
        .collect()
}

/// Calls `f` with each name of `e` and where it is (the path of argument
/// positions, a head being position 0), in order.
fn visit_names(
    e: &Expr,
    f: &mut impl FnMut(SymbolId, &[usize]),
    path: &mut Vec<usize>,
    room: &Room<'_>,
) {
    let ExprKind::Normal { head, args } = e.kind() else {
        return;
    };
    if room.out() {
        return;
    }
    if let (Some(system::Pattern), [name, p]) = (construct(e), args)
        && let Some(id) = name.as_symbol()
    {
        f(id, path);
        // The pattern it names is at the same place, for comparing.
        return visit_names(p, f, path, room);
    }
    path.push(0);
    visit_names(head, f, path, room);
    for (i, a) in args.iter().enumerate() {
        *path.last_mut().expect("pushed") = i + 1;
        visit_names(a, f, path, room);
    }
    path.pop();
}

/// For `p` and `q` the same pattern up to names: whether `p` names the same
/// at every two places where `q` does.
fn repeats_at_least(p: &Expr, q: &Expr, room: &Room<'_>) -> bool {
    let places = |e: &Expr| {
        let mut out: Vec<(Vec<usize>, SymbolId)> = Vec::new();
        visit_names(
            e,
            &mut |name, path| out.push((path.to_vec(), name)),
            &mut Vec::new(),
            room,
        );
        out
    };
    let (in_p, in_q) = (places(p), places(q));
    let name_in_p: HashMap<&[usize], SymbolId> =
        in_p.iter().map(|(path, n)| (path.as_slice(), *n)).collect();
    for (k, (a, x)) in in_q.iter().enumerate() {
        for (b, y) in &in_q[k + 1..] {
            if x == y {
                match (name_in_p.get(a.as_slice()), name_in_p.get(b.as_slice())) {
                    (Some(u), Some(v)) if u == v => {}
                    _ => return false,
                }
            }
        }
    }
    true
}

/// Whether `a` and `b` are the same left side, so that a definition for
/// `b` replaces one for `a`: as in Mathematica, the same up to a renaming
/// of their names (conditions included), a name used only once counting as
/// none (`x_g` and `_g` are the same), and `HoldPattern` as nothing.
pub(crate) fn same_lhs(
    a: (&Expr, &Shape),
    b: (&Expr, &Shape),
    room: &dyn Fn() -> bool,
) -> Result<bool, TooDeep> {
    if a.1.key != b.1.key {
        return Ok(false);
    }
    guarded(room, |room| {
        let mut renaming = Renaming::default();
        renaming.same(a.0, b.0, &a.1.significant, &b.1.significant, room)
    })
}

/// The names of a left side that matter for sameness: those that occur
/// more than once, as names or in conditions.
fn significant(e: &Expr, room: &Room<'_>) -> Vec<SymbolId> {
    let mut names = Vec::new();
    visit_names(e, &mut |name, _| names.push(name), &mut Vec::new(), room);
    names.sort_unstable_by_key(|n| n.index());
    names.dedup();
    names.retain(|&name| occurrences(e, name, room) > 1);
    names
}

/// How many times the symbol `id` occurs in `e`.
fn occurrences(e: &Expr, id: SymbolId, room: &Room<'_>) -> usize {
    match e.kind() {
        ExprKind::Symbol(s) if s == id => 1,
        ExprKind::Normal { .. } if room.out() => 0,
        ExprKind::Normal { head, args } => {
            occurrences(head, id, room)
                + args.iter().map(|a| occurrences(a, id, room)).sum::<usize>()
        }
        _ => 0,
    }
}

/// A one-to-one map between the significant names of two left sides,
/// which have few: a list of pairs.
#[derive(Debug, Default)]
struct Renaming {
    pairs: Vec<(SymbolId, SymbolId)>,
}

impl Renaming {
    fn same(
        &mut self,
        a: &Expr,
        b: &Expr,
        sa: &[SymbolId],
        sb: &[SymbolId],
        room: &Room<'_>,
    ) -> bool {
        let (a, b) = (bare(a, sa), bare(b, sb));
        match (a.kind(), b.kind()) {
            (ExprKind::Normal { head: ha, args: xa }, ExprKind::Normal { head: hb, args: xb }) => {
                !room.out()
                    && xa.len() == xb.len()
                    && self.same(ha, hb, sa, sb, room)
                    && xa
                        .iter()
                        .zip(xb)
                        .all(|(x, y)| self.same(x, y, sa, sb, room))
            }
            (ExprKind::Symbol(x), ExprKind::Symbol(y)) => {
                match (sa.contains(&x), sb.contains(&y)) {
                    (true, true) => self.pair(x, y),
                    (false, false) => x == y,
                    _ => false,
                }
            }
            _ => a == b,
        }
    }

    /// Pairs `x` with `y`, unless either is paired with another name.
    fn pair(&mut self, x: SymbolId, y: SymbolId) -> bool {
        match self.pairs.iter().find(|&&(a, b)| a == x || b == y) {
            Some(&(a, b)) => a == x && b == y,
            None => {
                self.pairs.push((x, y));
                true
            }
        }
    }
}

/// `e` without `HoldPattern`, and without a name that does not matter.
fn bare<'e>(mut e: &'e Expr, significant: &[SymbolId]) -> &'e Expr {
    loop {
        e = match (construct(e), e.args()) {
            (Some(system::HoldPattern), [p]) => p,
            (Some(system::Pattern), [name, p])
                if name.as_symbol().is_some_and(|n| !significant.contains(&n)) =>
            {
                p
            }
            _ => return e,
        };
    }
}
