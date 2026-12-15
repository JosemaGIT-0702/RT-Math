// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Source positions: [`Span`], and [`Spans`] for each node of an
//! expression.

use core::fmt;
use core::hash::{BuildHasherDefault, Hasher};
use std::collections::HashMap;

use rtm_core::Expr;

/// A range of the source text, in bytes: `start..end`.
///
/// Byte offsets keep spans cheap; [`Span::line_col`] turns one into the
/// line and column people read in messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    /// Offset of the first byte.
    pub start: usize,
    /// Offset just past the last byte.
    pub end: usize,
}

impl Span {
    /// The span `start..end`.
    pub const fn new(start: usize, end: usize) -> Span {
        Span { start, end }
    }

    /// Length in bytes.
    pub const fn len(self) -> usize {
        self.end - self.start
    }

    /// Whether the span covers no text, as the end-of-input token does.
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }

    /// The smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }

    /// The line and column where the span starts, both counted from 1. The
    /// column counts characters, not bytes; `\r\n` and `\n` both end a line.
    ///
    /// # Panics
    ///
    /// If the span starts beyond the end of `src` or inside a character.
    pub fn line_col(self, src: &str) -> (usize, usize) {
        let before = &src[..self.start];
        let line = before.bytes().filter(|&b| b == b'\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let column = before[line_start..].chars().count() + 1;
        (line, column)
    }
}

/// Where each node of a parsed expression was written, for messages that
/// point into the source (RFC 0002, "Parser implementation"). Filled by a
/// [`Parser`](crate::Parser) made [`with_spans`](crate::Parser::with_spans);
/// otherwise empty.
///
/// The table is keyed by node, not by value: the two `x` of `f[x, x]` have
/// their own spans. Nodes keep their spans while evaluation leaves them as
/// they are, so a message about a node looks up the node, or failing that
/// the nearest enclosing one that has a span.
///
/// Only nodes the text writes have a span: atoms, calls, brackets, and each
/// operator expression as a whole. Nodes the parser adds have none: the
/// head `Plus` of `a + b`, the `Times[-1, b]` of `a - b`, the `Blank[]` of
/// `x_`, the `Null` of an empty argument. A node in parentheses has the
/// span of its text without them: in `(a + b) c` the sum is `a + b`.
///
/// ```
/// use rtm_lang::{Contexts, Parser, Span};
///
/// let ctx = Contexts::default();
/// let src = "f[(a + b) c, -x]";
/// let parsed = Parser::new(src).with_spans().next_statement(&ctx).unwrap().unwrap();
/// let text = |e| parsed.spans.get(e).map(|s: Span| &src[s.start..s.end]);
///
/// assert_eq!(text(&parsed.expr), Some(src));
/// let [product, minus_x] = parsed.expr.args() else { panic!() };
/// assert_eq!(text(product), Some("(a + b) c"));
/// assert_eq!(text(&product.args()[0]), Some("a + b"));
/// assert_eq!(text(minus_x), Some("-x"));
/// // `Times`, the head of the product, is not written.
/// assert_eq!(text(product.head().unwrap()), None);
/// ```
#[derive(Clone, Default)]
pub struct Spans {
    /// Node address -> span.
    spans: HashMap<usize, Span, BuildHasherDefault<AddressHasher>>,
    /// The nodes, kept alive so that no other node takes their address,
    /// forgotten ones included.
    nodes: Vec<Expr>,
}

impl Spans {
    /// The span of this node, if the text wrote it.
    pub fn get(&self, node: &Expr) -> Option<Span> {
        self.at(node.as_ptr())
    }

    /// The span of the node at `address` ([`Expr::as_ptr`]), if the text
    /// wrote it. The table keeps its nodes alive, so an address it knows
    /// names no other node: one that may have been dropped since can be
    /// looked up without holding a clone of it.
    pub fn at(&self, address: *const ()) -> Option<Span> {
        self.spans.get(&(address as usize)).copied()
    }

    /// How many nodes have a span.
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    /// Whether no node has a span, as when spans were not asked for.
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Each node with its span, in the order they were read: inner nodes
    /// before the expressions around them.
    pub fn iter(&self) -> impl Iterator<Item = (&Expr, Span)> {
        self.nodes
            .iter()
            .filter_map(|node| Some((node, self.get(node)?)))
    }

    /// Gives `node` the span `span`, unless it has one: the first span
    /// recorded is the innermost, without parentheses.
    pub(crate) fn record(&mut self, node: &Expr, span: Span) {
        if let std::collections::hash_map::Entry::Vacant(slot) =
            self.spans.entry(node.as_ptr() as usize)
        {
            slot.insert(span);
            self.nodes.push(node.clone());
        }
    }

    /// Takes the span of `node`, which the parser replaced: the `2` of
    /// `-2`, which becomes the number `-2`.
    pub(crate) fn forget(&mut self, node: &Expr) {
        self.spans.remove(&(node.as_ptr() as usize));
    }
}

impl fmt::Debug for Spans {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// Hashes a node address: one multiplication, folded so that every bit of
/// the address reaches the bits the map uses.
#[derive(Default)]
struct AddressHasher(u64);

impl Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(self.0 ^ u64::from(b));
        }
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        let product = u128::from(n) * 0x9E37_79B9_7F4A_7C15;
        self.0 = (product as u64) ^ (product >> 64) as u64;
    }
}
