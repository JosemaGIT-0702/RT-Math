// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The user order (RFC 0001, "Canonical order"): Mathematica's order,
//! checked against Mathematica 15.

use core::cmp::Ordering::{self, Equal, Greater, Less};

use rtm_num::Number;

use super::{Expr, ExprKind, RECURSION_LIMIT};
use crate::symbol::SymbolId;
use crate::system;

#[cfg(test)]
mod tests;

impl Expr {
    /// The user order: the order of `Sort`, `Order` and `OrderedQ`, and the
    /// order in which sums and products are printed. It is Mathematica's,
    /// but for numbers, which follow [`Number`]'s order.
    ///
    /// 1. Numbers come first.
    /// 2. Products are compared factor by factor from their last factor,
    ///    a factor that is not a product being a product of one, and the
    ///    one with fewer factors first; then by their numbers, a missing
    ///    number counting as 1: `x < 2 x < x y < 2 x y < x^2 y`, and
    ///    `-x < x/2 < x`.
    /// 3. Powers are compared by base, then by exponent, `x` being `x^1`:
    ///    `x^-1 < Sqrt[x] < x < x^2 < x^a < y`.
    /// 4. Sums are compared like products, term by term from the last,
    ///    their numbers last, a missing one counting as 0:
    ///    `-1 + x < x < 1 + x`, `a < a + b < b`.
    /// 5. Other expressions: strings, then symbols, then normal
    ///    expressions (associations as their normal form). Strings and
    ///    symbols are compared alphabetically, letters before their
    ///    capitals at the first difference: `a < A < ab < aB < Ab < b`;
    ///    in symbols digits come before letters and `$` after them, in
    ///    strings punctuation and spaces count only to break ties
    ///    (`"aa" < "a-b" < "a b" < "ab"`). Normal expressions are compared
    ///    by head, then by number of arguments, then by arguments left to
    ///    right: `f[b] < f[a, b] < g[a]`.
    ///
    /// The order is total: two expressions compare equal only when they
    /// are equal, ties going to the canonical order. Below 64 levels of
    /// nesting it compares in the canonical order.
    pub fn user_cmp(&self, other: &Expr) -> Ordering {
        cmp(self, other, 0)
    }
}

fn cmp(a: &Expr, b: &Expr, depth: usize) -> Ordering {
    if Expr::ptr_eq(a, b) {
        return Equal;
    }
    if depth >= RECURSION_LIMIT {
        return a.cmp(b);
    }
    let order = match (a.as_number(), b.as_number()) {
        (Some(x), Some(y)) => x.cmp(y),
        (Some(_), None) => Less,
        (None, Some(_)) => Greater,
        (None, None) if a.has_head(system::Times) || b.has_head(system::Times) => {
            let (x, y) = (
                View::of(a, system::Times, depth),
                View::of(b, system::Times, depth),
            );
            sequences(&x, &y, &Number::ONE, depth, factor)
        }
        (None, None) => factor(a, b, depth),
    };
    order.then_with(|| a.cmp(b))
}

/// A product as its factors, or a sum as its terms: its numbers and the
/// rest, in the user order. Another expression is a product, or sum, of
/// itself.
struct View<'e> {
    numbers: &'e [Expr],
    rest: Vec<&'e Expr>,
}

impl<'e> View<'e> {
    fn of(e: &'e Expr, head: SymbolId, depth: usize) -> View<'e> {
        if !e.has_head(head) {
            return View {
                numbers: &[],
                rest: vec![e],
            };
        }
        // Numbers come first in the canonical order; the rest is stored in
        // the canonical order, not the user order.
        let args = e.args();
        let k = args.iter().take_while(|x| x.as_number().is_some()).count();
        let mut rest: Vec<&Expr> = args[k..].iter().collect();
        if rest
            .windows(2)
            .any(|w| cmp(w[0], w[1], depth + 1) == Greater)
        {
            rest.sort_by(|x, y| cmp(x, y, depth + 1));
        }
        View {
            numbers: &args[..k],
            rest,
        }
    }
}

/// Two products, or sums, compared from their last factors; then the one
/// with fewer first; then their numbers, `default` for a missing one.
fn sequences(
    a: &View<'_>,
    b: &View<'_>,
    default: &Number,
    depth: usize,
    element: fn(&Expr, &Expr, usize) -> Ordering,
) -> Ordering {
    fn first<'a>(v: &View<'a>) -> Option<&'a Number> {
        v.numbers.first().and_then(Expr::as_number)
    }
    for (x, y) in a.rest.iter().rev().zip(b.rest.iter().rev()) {
        match element(x, y, depth + 1) {
            Equal => {}
            unequal => return unequal,
        }
    }
    a.rest
        .len()
        .cmp(&b.rest.len())
        .then_with(|| first(a).unwrap_or(default).cmp(first(b).unwrap_or(default)))
        .then_with(|| a.numbers.len().cmp(&b.numbers.len()))
}

/// The base and exponent of a power: a call of `Power` with two
/// arguments. Another call of `Power` is compared as any other call.
fn power(e: &Expr) -> Option<(&Expr, &Expr)> {
    match e.args() {
        [b, n] if e.has_head(system::Power) => Some((b, n)),
        _ => None,
    }
}

/// Two factors: by base, then by exponent.
fn factor(x: &Expr, y: &Expr, depth: usize) -> Ordering {
    let (px, py) = (power(x), power(y));
    if px.is_none() && py.is_none() {
        return base(x, y, depth);
    }
    let (bx, ex) = px.map_or((x, None), |(b, n)| (b, Some(n)));
    let (by, ey) = py.map_or((y, None), |(b, n)| (b, Some(n)));
    base(bx, by, depth + 1).then_with(|| exponent(ex, ey, depth + 1))
}

/// Two exponents, a missing one being 1.
fn exponent(x: Option<&Expr>, y: Option<&Expr>, depth: usize) -> Ordering {
    let one = |e: &Expr| match e.as_number() {
        Some(n) => Number::ONE.cmp(n),
        None => Less,
    };
    match (x, y) {
        (Some(x), Some(y)) => cmp(x, y, depth),
        (None, None) => Equal,
        (Some(x), None) => one(x).reverse(),
        (None, Some(y)) => one(y),
    }
}

/// Two bases of powers: as sums.
fn base(x: &Expr, y: &Expr, depth: usize) -> Ordering {
    if x.has_head(system::Plus) || y.has_head(system::Plus) {
        let (a, b) = (
            View::of(x, system::Plus, depth),
            View::of(y, system::Plus, depth),
        );
        return sequences(&a, &b, &Number::ZERO, depth, term);
    }
    term(x, y, depth)
}

/// Two terms of sums: products, powers and sums (in a sum not flattened)
/// as such, other expressions by kind.
fn term(x: &Expr, y: &Expr, depth: usize) -> Ordering {
    let compound =
        |e: &Expr| e.has_head(system::Times) || power(e).is_some() || e.has_head(system::Plus);
    if compound(x) || compound(y) {
        return cmp(x, y, depth);
    }
    other(x, y, depth)
}

/// Rank of each kind of expression after numbers.
fn kind(e: &Expr) -> u8 {
    match e.kind() {
        ExprKind::Number(_) => 0,
        ExprKind::String(_) => 1,
        ExprKind::Symbol(_) => 2,
        ExprKind::Normal { .. } | ExprKind::Association(_) => 3,
    }
}

/// Two expressions that are neither products, powers nor sums.
fn other(x: &Expr, y: &Expr, depth: usize) -> Ordering {
    match (x.kind(), y.kind()) {
        (ExprKind::Number(m), ExprKind::Number(n)) => m.cmp(n),
        (ExprKind::String(s), ExprKind::String(t)) => strings(s, t),
        (ExprKind::Symbol(s), ExprKind::Symbol(t)) => symbols(s, t),
        (ExprKind::Association(a), _) => other(&a.to_normal(), y, depth),
        (_, ExprKind::Association(b)) => other(x, &b.to_normal(), depth),
        (ExprKind::Normal { head: f, args: xs }, ExprKind::Normal { head: g, args: ys }) => {
            cmp(f, g, depth + 1)
                .then_with(|| xs.len().cmp(&ys.len()))
                .then_with(|| {
                    xs.iter()
                        .zip(ys)
                        .map(|(p, q)| cmp(p, q, depth + 1))
                        .find(|o| *o != Equal)
                        .unwrap_or(Equal)
                })
        }
        _ => kind(x).cmp(&kind(y)),
    }
}

/// A letter's place in the alphabet: its small letter.
fn letter(c: char) -> u32 {
    c.to_lowercase().next().unwrap_or(c) as u32
}

/// Ties of letters: the first letter that differs in case, small first.
fn case(s: &str, t: &str) -> Ordering {
    s.chars()
        .zip(t.chars())
        .find(|(c, d)| c != d)
        .map_or(Equal, |(c, d)| d.is_lowercase().cmp(&c.is_lowercase()))
}

/// Symbols by short name: digits, then letters, then `$`; then by case;
/// then as the canonical order does.
fn symbols(s: SymbolId, t: SymbolId) -> Ordering {
    if s == t {
        return Equal;
    }
    let (m, n) = (s.name(), t.name());
    let key = |c: char| match c {
        '0'..='9' => (0, c as u32),
        '$' => (2, 0),
        _ => (1, letter(c)),
    };
    let (x, y) = (m.short(), n.short());
    x.chars()
        .map(key)
        .cmp(y.chars().map(key))
        .then_with(|| case(x, y))
        .then_with(|| s.cmp_by_name(t))
}

/// Strings by their letters and digits, digits first; then with their
/// other characters too, punctuation, then spaces, then digits, then
/// letters; then by case; then by code points.
fn strings(s: &str, t: &str) -> Ordering {
    let alphabetic = |c: char| -> Option<(u8, u32)> {
        if c.is_numeric() {
            Some((0, c as u32))
        } else if c.is_alphabetic() {
            Some((1, letter(c)))
        } else {
            None
        }
    };
    let every = |c: char| -> (u8, u32) {
        match alphabetic(c) {
            Some((k, v)) => (k + 2, v),
            None if c.is_whitespace() => (1, c as u32),
            None => (0, c as u32),
        }
    };
    s.chars()
        .filter_map(alphabetic)
        .cmp(t.chars().filter_map(alphabetic))
        .then_with(|| s.chars().map(every).cmp(t.chars().map(every)))
        .then_with(|| case(s, t))
        .then_with(|| s.cmp(t))
}
