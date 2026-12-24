// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The expression type (RFC 0001, "The expression type").

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};

use rtm_num::{Integer, Number, Rational, Real};

use crate::hash::{StableHasher, Tag};
use crate::symbol::SymbolId;
use crate::system;

mod association;
mod order;
#[cfg(test)]
mod tests;
mod user_order;

pub use association::{Association, NotARule};

/// An expression: an atom (symbol, number, string or association) or a
/// normal expression `head[arg1, arg2, ...]`, whose head is itself an
/// expression.
///
/// `Expr` is immutable and cheap to clone (one atomic increment): clones
/// and transformed expressions share unchanged subtrees. It is `Send` and
/// `Sync`.
///
/// Equality (`==`) is structural identity, Mathematica's `SameQ`: `1`,
/// `1.` and a 30-digit `1` are three different expressions, and so are the
/// symbol `x` and the string `"x"`. Mathematical equality (`Equal`) is the
/// evaluator's job. Normal expressions carry a structural hash computed
/// when they are built, so comparing two that differ is usually O(1).
///
/// Very deep expressions are safe: comparing them recurses only 64 levels
/// deep and continues in a loop below that, and dropping uses a loop, so
/// depth is limited by memory, not by the call stack.
#[derive(Clone)]
pub struct Expr(Arc<Node>);

/// The node layout is private (RFC 0001), so it can change without breaking
/// any code outside this module.
enum Node {
    Symbol(Symbol),
    Number(Number),
    String(Box<str>),
    Normal(Normal),
    Association(Box<Association>),
}

/// A symbol node keeps copies of its table data, so comparing and hashing
/// symbols never reads the table. The node is 48 bytes for normal
/// expressions anyway, so this costs no memory.
struct Symbol {
    id: SymbolId,
    /// Whether the symbol is temporary: the table counts its nodes (RFC
    /// 0001, "Symbols").
    temporary: bool,
    /// Order key: the first 8 bytes of the short name.
    key: u64,
    hash: u64,
}

impl Drop for Symbol {
    fn drop(&mut self) {
        if self.temporary {
            self.id.drop_node();
        }
    }
}

/// How many levels `==` and `cmp` descend by recursion before switching to
/// a loop with a work list on the heap. Typical expressions are far
/// shallower, so they compare without allocating; deeper ones still cannot
/// overflow the stack.
const RECURSION_LIMIT: usize = 64;

struct Normal {
    head: Expr,
    /// The arguments, apart from the head: a vector of arguments built by
    /// the caller becomes this array without being copied.
    args: Box<[Expr]>,
    /// Structural hash of the whole expression in the low 56 bits, flags in
    /// the top 8. Flags depend only on structure, so the whole word is still
    /// a valid hash; sharing it keeps the node at 48 bytes.
    hash: u64,
    /// The evaluator's stamp ([`EvalStamp`]), 0 when none. The only part of
    /// a node that changes after construction; it never affects the value,
    /// hash or order.
    stamp: AtomicU64,
}

/// Bits of [`Normal::hash`] holding the hash proper.
const HASH_MASK: u64 = (1 << 56) - 1;
/// Flag: the expression contains a pattern construct.
const CONTAINS_PATTERN: u64 = 1 << 56;
/// Flag: the expression is a pattern construct, a call of one of the heads
/// of [`is_pattern_head`]. Not passed on to the expressions containing it.
const PATTERN_CONSTRUCT: u64 = 1 << 57;
/// The flags a node passes on to the expressions containing it.
const INHERITED: u64 = CONTAINS_PATTERN;

/// Heads that make an expression a pattern construct: an expression without
/// any of them matches only itself. Erring towards too many heads is safe;
/// too few is not, so `Verbatim` and `HoldPattern` count: `Verbatim[a]` and
/// `HoldPattern[a]` match `a`, not themselves.
fn is_pattern_head(head: &Expr) -> bool {
    head.as_symbol().is_some_and(|id| {
        matches!(
            id,
            system::Blank
                | system::BlankSequence
                | system::BlankNullSequence
                | system::Pattern
                | system::Optional
                | system::Condition
                | system::PatternTest
                | system::Alternatives
                | system::Repeated
                | system::RepeatedNull
                | system::Except
                | system::Verbatim
                | system::HoldPattern
                | system::PatternSequence
                | system::OrderlessPatternSequence
                | system::KeyValuePattern
                | system::Longest
                | system::Shortest
        )
    })
}

/// A token for "evaluated under these definitions" (RFC 0001, "The
/// expression type").
///
/// The evaluator takes a fresh stamp whenever a session's definitions change
/// (and when the session starts), and marks the normal expressions it finds
/// already fully evaluated with [`Expr::mark_evaluated`]. Later, if
/// [`Expr::is_evaluated`] says the node carries the session's current stamp,
/// the evaluator can skip it.
///
/// Stamps come from one counter for the whole process, so no two sessions,
/// nor two definition versions of one session, ever share a stamp. That is
/// what the RFC's "session id and definitions version" pair guarantees,
/// packed into 64 bits that never run out (at a billion new stamps per
/// second, 584 years).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EvalStamp(NonZeroU64);

impl EvalStamp {
    /// A stamp never handed out before in this process.
    pub fn fresh() -> EvalStamp {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Relaxed);
        EvalStamp(NonZeroU64::new(n).expect("2^64 stamps"))
    }
}

/// A borrowed view of an expression, for matching on its kind.
#[derive(Debug, Clone, Copy)]
pub enum ExprKind<'a> {
    /// A symbol.
    Symbol(SymbolId),
    /// A number: an integer, a rational with denominator > 1, or a real.
    Number(&'a Number),
    /// A string.
    String(&'a str),
    /// An association `<|key -> value, ...|>`: an atom holding its rules.
    Association(&'a Association),
    /// A normal expression `head[args...]`.
    Normal {
        /// The head.
        head: &'a Expr,
        /// The arguments, possibly none.
        args: &'a [Expr],
    },
}

impl Expr {
    /// The symbol `id` as an expression. A temporary symbol counts the
    /// node, so that the evaluator can tell when nothing refers to it any
    /// more ([`SymbolId::node_count`]).
    ///
    /// # Panics
    ///
    /// If `id` was released ([`SymbolId::release`]).
    pub fn symbol(id: SymbolId) -> Expr {
        let (key, hash, temporary) = id.new_node();
        Expr(Arc::new(Node::Symbol(Symbol {
            id,
            temporary,
            key,
            hash,
        })))
    }

    /// A number as an expression.
    pub fn number(n: impl Into<Number>) -> Expr {
        Expr(Arc::new(Node::Number(n.into())))
    }

    /// A string as an expression.
    pub fn string(s: impl Into<Box<str>>) -> Expr {
        Expr(Arc::new(Node::String(s.into())))
    }

    /// The normal expression `head[args...]`.
    ///
    /// Arguments are stored as given: sorting the arguments of `Orderless`
    /// heads and flattening `Flat` ones is the evaluator's job, because
    /// attributes belong to a session.
    ///
    /// A `Vec` of arguments becomes the node's array as it is, without a
    /// copy (when its capacity is its length).
    pub fn normal(head: impl Into<Expr>, args: impl IntoIterator<Item = Expr>) -> Expr {
        let args: Vec<Expr> = args.into_iter().collect();
        Expr(Arc::new(Node::Normal(Normal::new(
            head.into(),
            args.into_boxed_slice(),
        ))))
    }

    /// The expression's kind, with borrowed contents.
    #[inline]
    pub fn kind(&self) -> ExprKind<'_> {
        match &*self.0 {
            Node::Symbol(s) => ExprKind::Symbol(s.id),
            Node::Number(n) => ExprKind::Number(n),
            Node::String(s) => ExprKind::String(s),
            Node::Association(a) => ExprKind::Association(a),
            Node::Normal(n) => ExprKind::Normal {
                head: &n.head,
                args: &n.args,
            },
        }
    }

    /// The symbol, if the expression is one.
    #[inline]
    pub fn as_symbol(&self) -> Option<SymbolId> {
        match &*self.0 {
            Node::Symbol(s) => Some(s.id),
            _ => None,
        }
    }

    /// The number, if the expression is one.
    #[inline]
    pub fn as_number(&self) -> Option<&Number> {
        match &*self.0 {
            Node::Number(n) => Some(n),
            _ => None,
        }
    }

    /// The string's contents, if the expression is a string.
    #[inline]
    pub fn as_str(&self) -> Option<&str> {
        match &*self.0 {
            Node::String(s) => Some(s),
            _ => None,
        }
    }

    /// The association, if the expression is one.
    #[inline]
    pub fn as_association(&self) -> Option<&Association> {
        match &*self.0 {
            Node::Association(a) => Some(a),
            _ => None,
        }
    }

    /// Whether the expression is an atom: a symbol, number, string or
    /// association.
    #[inline]
    pub fn is_atom(&self) -> bool {
        !matches!(&*self.0, Node::Normal(_))
    }

    /// Whether the expression is the symbol `id`.
    #[inline]
    pub fn is_symbol(&self, id: SymbolId) -> bool {
        self.as_symbol() == Some(id)
    }

    /// The head of a normal expression; `None` for atoms. (Mathematica's
    /// `Head` also gives heads of atoms, such as `Integer`; that is the
    /// evaluator's job.)
    #[inline]
    pub fn head(&self) -> Option<&Expr> {
        match &*self.0 {
            Node::Normal(n) => Some(&n.head),
            _ => None,
        }
    }

    /// The arguments of a normal expression; empty for atoms.
    #[inline]
    pub fn args(&self) -> &[Expr] {
        match &*self.0 {
            Node::Normal(n) => &n.args,
            _ => &[],
        }
    }

    /// Whether the expression is a normal expression whose head is the
    /// symbol `id`, as in `e.has_head(system::Plus)`.
    #[inline]
    pub fn has_head(&self, id: SymbolId) -> bool {
        self.head().is_some_and(|h| h.is_symbol(id))
    }

    /// The structural hash: equal expressions have equal hashes. It is the
    /// same on every run of the same build, and is never written to disk or
    /// shown, so it may change between versions.
    pub fn structural_hash(&self) -> u64 {
        match &*self.0 {
            Node::Symbol(s) => s.hash,
            Node::Number(n) => StableHasher::of(Tag::Number, n),
            Node::String(s) => StableHasher::of(Tag::String, s),
            Node::Normal(n) => n.hash,
            Node::Association(a) => a.normal.hash,
        }
    }

    /// Whether the expression contains a pattern construct anywhere, heads
    /// included: a call of `Blank` (`_`, `__`, `___`), `Pattern`,
    /// `Optional`, `Condition`, `PatternTest`, `Alternatives`, `Repeated`,
    /// `RepeatedNull`, `Except`, `Verbatim`, `HoldPattern`,
    /// `PatternSequence`, `OrderlessPatternSequence`, `KeyValuePattern`,
    /// `Longest` or `Shortest`. When `false`, the expression matches only
    /// itself, so matching against it is a plain `==`. Known at
    /// construction, O(1).
    #[inline]
    pub fn contains_pattern(&self) -> bool {
        self.flags() & CONTAINS_PATTERN != 0
    }

    /// The head, if the expression is a pattern construct, a call of one of
    /// the heads [`contains_pattern`](Self::contains_pattern) lists:
    /// `Blank` for `_`, `Pattern` for `x_`. Known at construction, O(1).
    #[inline]
    pub fn pattern_construct(&self) -> Option<SymbolId> {
        match &*self.0 {
            Node::Normal(n) if n.hash & PATTERN_CONSTRUCT != 0 => n.head.as_symbol(),
            _ => None,
        }
    }

    /// Flag bits of the node (none for atoms other than associations).
    #[inline]
    fn flags(&self) -> u64 {
        match &*self.0 {
            Node::Normal(n) => n.hash & !HASH_MASK,
            Node::Association(a) => a.normal.hash & !HASH_MASK,
            _ => 0,
        }
    }

    /// Marks the expression as fully evaluated under `stamp`. Does nothing
    /// for atoms, which carry no stamp: evaluating one is a single lookup,
    /// and an association is not evaluated again once built, as in
    /// Mathematica.
    ///
    /// Takes `&self`: the stamp is the one part of a node that changes after
    /// construction. Clones share the node and so the stamp.
    #[inline]
    pub fn mark_evaluated(&self, stamp: EvalStamp) {
        if let Node::Normal(n) = &*self.0 {
            n.stamp.store(stamp.0.get(), Relaxed);
        }
    }

    /// Whether the expression was marked evaluated under `stamp` and not
    /// re-marked since. Always `false` for atoms.
    #[inline]
    pub fn is_evaluated(&self, stamp: EvalStamp) -> bool {
        match &*self.0 {
            Node::Normal(n) => n.stamp.load(Relaxed) == stamp.0.get(),
            _ => false,
        }
    }

    /// Whether two expressions are the same node in memory. `true` implies
    /// `a == b`; the converse does not hold.
    #[inline]
    pub fn ptr_eq(a: &Expr, b: &Expr) -> bool {
        Arc::ptr_eq(&a.0, &b.0)
    }

    /// The address of the node, for tables keyed by node rather than by
    /// value, such as the parser's source spans: two expressions have the
    /// same address exactly when [`ptr_eq`](Self::ptr_eq) holds. An address
    /// names the node only while a clone of it is alive; after that it may
    /// be given to another node, so such a table keeps a clone.
    pub fn as_ptr(&self) -> *const () {
        Arc::as_ptr(&self.0).cast()
    }

    /// How many expressions share this node: clones count, equal nodes
    /// made apart do not. Collecting temporary symbols compares it with the
    /// handles it finds, to see what is held from elsewhere (RFC 0007,
    /// "Scoping and contexts"). Another thread may change it at any time.
    pub fn ref_count(&self) -> usize {
        Arc::strong_count(&self.0)
    }
}

impl Normal {
    /// The node for `head[args...]`, with its hash and flags. An
    /// association's rules are kept in one too, so it hashes exactly like
    /// the normal expression `Association[rule, ...]`.
    fn new(head: Expr, args: Box<[Expr]>) -> Normal {
        let mut h = StableHasher::new(Tag::Normal);
        h.add(head.structural_hash());
        let mut flags = head.flags() & INHERITED;
        for item in &args {
            h.add(item.structural_hash());
            flags |= item.flags() & INHERITED;
        }
        if is_pattern_head(&head) {
            flags |= CONTAINS_PATTERN | PATTERN_CONSTRUCT;
        }
        h.add(1 + args.len() as u64);
        Normal {
            head,
            args,
            hash: (h.finish() & HASH_MASK) | flags,
            stamp: AtomicU64::new(0),
        }
    }

    /// The number of items: the head and the arguments.
    #[inline]
    fn len(&self) -> usize {
        1 + self.args.len()
    }

    /// The head, then the arguments.
    #[inline]
    fn items(&self) -> core::iter::Chain<core::iter::Once<&Expr>, core::slice::Iter<'_, Expr>> {
        core::iter::once(&self.head).chain(self.args.iter())
    }

    /// Takes the children of the node, dropping those it owns alone by
    /// recursion to [`RECURSION_LIMIT`] levels below `depth` and handing
    /// deeper ones to `deep`, a work list: no drop recurses further, and
    /// one with nothing deep allocates nothing.
    fn dismantle(&mut self, depth: usize, deep: &mut Vec<Expr>) {
        for a in core::mem::take(&mut self.args) {
            release(a, depth, deep);
        }
        if self.head.is_compound() {
            let head = core::mem::replace(&mut self.head, placeholder());
            release(head, depth, deep);
        }
    }
}

/// Drops `e`, taking its children apart first if it is a node owned alone
/// (see [`Normal::dismantle`]).
fn release(e: Expr, depth: usize, deep: &mut Vec<Expr>) {
    if !e.is_compound() {
        return;
    }
    if depth >= RECURSION_LIMIT {
        deep.push(e);
        return;
    }
    match Arc::into_inner(e.0) {
        Some(Node::Normal(mut n)) => n.dismantle(depth + 1, deep),
        Some(Node::Association(mut a)) => a.normal.dismantle(depth + 1, deep),
        _ => {}
    }
}

/// What a dismantled node keeps as its head: a symbol, which drops at
/// once. One node shared by all, taken only for heads that are normal
/// expressions themselves.
fn placeholder() -> Expr {
    static PLACEHOLDER: LazyLock<Expr> = LazyLock::new(|| Expr::symbol(system::Null));
    PLACEHOLDER.clone()
}

impl Expr {
    /// Whether the node is a normal expression or an association.
    #[inline]
    fn is_compound(&self) -> bool {
        matches!(&*self.0, Node::Normal(_) | Node::Association(_))
    }
}

/// The items of two nodes that both have them (normal expressions or
/// associations), and their order should all items be equal: a normal
/// expression before an association. `None` if either is another atom.
///
/// One match on both kinds, so comparing two atoms or two normal
/// expressions costs what it did before associations existed.
#[inline(always)]
fn compounds<'a>(a: &'a Node, b: &'a Node) -> Option<(&'a Normal, &'a Normal, Ordering)> {
    match (a, b) {
        (Node::Normal(x), Node::Normal(y)) => Some((x, y, Ordering::Equal)),
        (Node::Association(x), Node::Association(y)) => {
            Some((&x.normal, &y.normal, Ordering::Equal))
        }
        (Node::Normal(x), Node::Association(y)) => Some((x, &y.normal, Ordering::Less)),
        (Node::Association(x), Node::Normal(y)) => Some((&x.normal, y, Ordering::Greater)),
        _ => None,
    }
}

#[cfg(test)]
impl Expr {
    /// A copy where every normal node and association has hash 0, so that
    /// comparisons cannot use hashes and have to look at structure.
    pub(crate) fn without_hashes(&self) -> Expr {
        let (n, is_association) = match &*self.0 {
            Node::Normal(n) => (n, false),
            Node::Association(a) => (&a.normal, true),
            _ => return self.clone(),
        };
        let normal = Normal {
            head: n.head.without_hashes(),
            args: n.args.iter().map(Expr::without_hashes).collect(),
            hash: 0,
            stamp: AtomicU64::new(0),
        };
        Expr(Arc::new(if is_association {
            Node::Association(Box::new(Association::unindexed(normal)))
        } else {
            Node::Normal(normal)
        }))
    }
}

impl PartialEq for Expr {
    #[inline]
    fn eq(&self, other: &Expr) -> bool {
        // Two symbols, the commonest comparison (heads), without a call.
        if let (Node::Symbol(x), Node::Symbol(y)) = (&*self.0, &*other.0) {
            return x.id == y.id;
        }
        eq_at(self, other, 0)
    }
}

/// `==` by recursion, handing over to [`eq_loop`] at [`RECURSION_LIMIT`].
fn eq_at(a: &Expr, b: &Expr, depth: usize) -> bool {
    if Expr::ptr_eq(a, b) {
        return true;
    }
    match compounds(&a.0, &b.0) {
        Some((x, y, tie)) => {
            if x.hash != y.hash || x.len() != y.len() || tie.is_ne() {
                return false;
            }
            if depth == RECURSION_LIMIT {
                return eq_loop(a, b);
            }
            eq_at(&x.head, &y.head, depth + 1)
                && x.args
                    .iter()
                    .zip(y.args.iter())
                    .all(|(p, q)| eq_at(p, q, depth + 1))
        }
        None => eq_atoms(&a.0, &b.0),
    }
}

/// Whether two nodes, not both normal expressions or associations, are
/// equal.
fn eq_atoms(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Symbol(x), Node::Symbol(y)) => x.id == y.id,
        (Node::Number(x), Node::Number(y)) => x == y,
        (Node::String(x), Node::String(y)) => x == y,
        _ => false,
    }
}

/// `==` with a work list instead of recursion, for any depth.
fn eq_loop(a: &Expr, b: &Expr) -> bool {
    let mut pending: Vec<(&Expr, &Expr)> = Vec::new();
    let (mut a, mut b) = (a, b);
    loop {
        if !Expr::ptr_eq(a, b) {
            match compounds(&a.0, &b.0) {
                Some((x, y, tie)) => {
                    if x.hash != y.hash || x.len() != y.len() || tie.is_ne() {
                        return false;
                    }
                    // Reversed, so heads are compared first.
                    pending.extend(x.args.iter().zip(y.args.iter()).rev());
                    pending.push((&x.head, &y.head));
                }
                None => {
                    if !eq_atoms(&a.0, &b.0) {
                        return false;
                    }
                }
            }
        }
        match pending.pop() {
            Some((x, y)) => (a, b) = (x, y),
            None => return true,
        }
    }
}

impl Eq for Expr {}

impl Hash for Expr {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.structural_hash());
    }
}

impl Drop for Normal {
    // The default drop recurses once per level and overflows the stack on
    // deep expressions. Instead, children this node owns alone are taken
    // apart by a bounded recursion, and those deeper go to a work list.
    fn drop(&mut self) {
        // Nothing to take apart: a call without arguments, or a node
        // already taken apart.
        if self.args.is_empty() && !self.head.is_compound() {
            return;
        }
        let mut deep: Vec<Expr> = Vec::new();
        self.dismantle(0, &mut deep);
        while let Some(e) = deep.pop() {
            release(e, 0, &mut deep);
        }
    }
}

/// Writes the expression in `FullForm` style, with short symbol names:
/// `Plus[x, Times[2, y], "s"]`. Printing proper, with contexts, operators
/// and `InputForm`, belongs to `rtm-lang`.
impl fmt::Debug for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        enum Item<'a> {
            Expr(&'a Expr),
            Text(&'static str),
        }
        // A work list instead of recursion, like `eq` and `drop`.
        let mut pending = vec![Item::Expr(self)];
        while let Some(item) = pending.pop() {
            match item {
                Item::Text(s) => f.write_str(s)?,
                Item::Expr(e) => match e.kind() {
                    ExprKind::Symbol(id) => f.write_str(id.name().short())?,
                    ExprKind::Number(n) => write!(f, "{n}")?,
                    ExprKind::String(s) => write!(f, "{s:?}")?,
                    ExprKind::Association(a) => {
                        pending.push(Item::Text("]"));
                        for (i, rule) in a.rules().iter().enumerate().rev() {
                            pending.push(Item::Expr(rule));
                            if i > 0 {
                                pending.push(Item::Text(", "));
                            }
                        }
                        pending.push(Item::Text("Association["));
                    }
                    ExprKind::Normal { head, args } => {
                        pending.push(Item::Text("]"));
                        for (i, arg) in args.iter().enumerate().rev() {
                            pending.push(Item::Expr(arg));
                            if i > 0 {
                                pending.push(Item::Text(", "));
                            }
                        }
                        pending.push(Item::Text("["));
                        pending.push(Item::Expr(head));
                    }
                },
            }
        }
        Ok(())
    }
}

impl From<SymbolId> for Expr {
    fn from(id: SymbolId) -> Expr {
        Expr::symbol(id)
    }
}

impl From<Number> for Expr {
    fn from(n: Number) -> Expr {
        Expr::number(n)
    }
}

impl From<Integer> for Expr {
    fn from(n: Integer) -> Expr {
        Expr::number(n)
    }
}

impl From<Rational> for Expr {
    /// A rational with denominator 1 becomes an integer.
    fn from(n: Rational) -> Expr {
        Expr::number(n)
    }
}

impl From<Real> for Expr {
    fn from(x: Real) -> Expr {
        Expr::number(x)
    }
}

impl From<i64> for Expr {
    fn from(n: i64) -> Expr {
        Expr::number(Integer::from(n))
    }
}
