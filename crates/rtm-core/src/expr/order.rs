// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The canonical order (RFC 0001, "Canonical order").

use core::cmp::Ordering;
use core::slice;

use super::{Expr, Node, RECURSION_LIMIT};

#[cfg(test)]
mod tests;

/// The canonical order: the order in which the evaluator stores the
/// arguments of `Orderless` heads such as `Plus` and `Times`.
///
/// 1. Kinds: numbers, then strings, then symbols, then normal expressions.
/// 2. Numbers by value; equal values exact first, then machine reals, then
///    big reals by increasing precision: `1/2 < 1 < 1. < 1.`30`.
/// 3. Strings byte by byte (Unicode code point order).
/// 4. Symbols by short name, then by context, byte by byte
///    ([`SymbolId::cmp_by_name`](crate::SymbolId::cmp_by_name)).
/// 5. Normal expressions by head, then by arguments left to right; when one
///    argument list is a prefix of the other, the shorter comes first:
///    `f[a] < f[a, b] < f[b] < g[a]`.
///
/// So `3 + "s" + a + f[a] + f[a, b] + f[b] + g[a]` is in canonical order.
///
/// The order is total, agrees with `==`, and depends only on structure and
/// names: never on hashes, symbol ids or memory addresses, so it is the
/// same on every run and platform. It is stable within a major engine
/// version (RFC 0001).
///
/// It is not the order `Sort` uses, which is a separate user order, and
/// printers may show terms in yet another order.
///
/// Comparison recurses only 64 levels deep and continues in a loop below
/// that, so very deep expressions cannot overflow the stack.
impl Ord for Expr {
    fn cmp(&self, other: &Expr) -> Ordering {
        cmp_at(self, other, 0)
    }
}

/// The order by recursion, handing over to [`cmp_loop`] at
/// [`RECURSION_LIMIT`].
fn cmp_at(a: &Expr, b: &Expr, depth: usize) -> Ordering {
    if Expr::ptr_eq(a, b) {
        return Ordering::Equal;
    }
    match (&*a.0, &*b.0) {
        (Node::Normal(x), Node::Normal(y)) => {
            if depth == RECURSION_LIMIT {
                return cmp_loop(a, b);
            }
            for (p, q) in x.items.iter().zip(y.items.iter()) {
                match cmp_at(p, q, depth + 1) {
                    Ordering::Equal => {}
                    unequal => return unequal,
                }
            }
            // One list is a prefix of the other: the shorter comes first.
            x.items.len().cmp(&y.items.len())
        }
        (x, y) => cmp_atoms(x, y),
    }
}

/// The order with a work list instead of recursion, for any depth.
fn cmp_loop(a: &Expr, b: &Expr) -> Ordering {
    // For each pair of normal expressions being walked, the items (head,
    // then arguments) of both still to compare.
    let mut pending: Vec<(slice::Iter<'_, Expr>, slice::Iter<'_, Expr>)> = Vec::new();
    let (mut a, mut b) = (a, b);
    loop {
        if !Expr::ptr_eq(a, b) {
            match (&*a.0, &*b.0) {
                (Node::Normal(x), Node::Normal(y)) => {
                    pending.push((x.items.iter(), y.items.iter()));
                }
                (x, y) => match cmp_atoms(x, y) {
                    Ordering::Equal => {}
                    unequal => return unequal,
                },
            }
        }
        // The next pair to compare, finishing walks that are done.
        loop {
            let Some((xs, ys)) = pending.last_mut() else {
                return Ordering::Equal;
            };
            match (xs.next(), ys.next()) {
                (Some(x), Some(y)) => {
                    (a, b) = (x, y);
                    break;
                }
                (None, Some(_)) => return Ordering::Less,
                (Some(_), None) => return Ordering::Greater,
                (None, None) => {
                    pending.pop();
                }
            }
        }
    }
}

impl PartialOrd for Expr {
    fn partial_cmp(&self, other: &Expr) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Rank of each kind of node.
fn kind(node: &Node) -> u8 {
    match node {
        Node::Number(_) => 0,
        Node::String(_) => 1,
        Node::Symbol(_) => 2,
        Node::Normal(_) => 3,
    }
}

/// Compares two nodes that are not both normal expressions.
fn cmp_atoms(a: &Node, b: &Node) -> Ordering {
    match (a, b) {
        (Node::Number(x), Node::Number(y)) => x.cmp(y),
        (Node::String(x), Node::String(y)) => x.cmp(y),
        // Most symbols differ in the first 8 bytes of their short names; the
        // table is read only when those agree.
        (Node::Symbol(x), Node::Symbol(y)) => {
            x.key.cmp(&y.key).then_with(|| x.id.cmp_by_name(y.id))
        }
        _ => kind(a).cmp(&kind(b)),
    }
}
