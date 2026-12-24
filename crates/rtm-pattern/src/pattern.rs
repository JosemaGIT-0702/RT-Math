// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Patterns analyzed for matching.

use rtm_core::{Expr, ExprKind, SymbolId, system};

use crate::error::{PatternError, PatternErrorKind};
use crate::template::Template;

/// A pattern, analyzed once for matching (RFC 0007, "Pattern matching").
///
/// Analysis checks every construct ([`PatternError`]), gives each pattern
/// name a slot for its value, and records how many elements each part can
/// match, so that matching can skip what cannot fit. Parts without a
/// pattern construct ([`Expr::contains_pattern`]) are kept whole and
/// compared with `==`.
///
/// `HoldPattern[p]` is analyzed as `p` and `Verbatim[e]` as the literal
/// `e`: they only matter to evaluation, which has happened by now. Unlike
/// Mathematica, a call pattern with the head `Verbatim[f]` therefore
/// matches with `f`'s attributes (RFC 0007, "`Verbatim` heads").
#[derive(Debug, Clone)]
pub struct Pattern {
    expr: Expr,
    pub(crate) root: Node,
    names: Box<[SymbolId]>,
}

/// How many elements of a sequence a part of a pattern can match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Len {
    pub(crate) min: usize,
    /// [`usize::MAX`] for no limit.
    pub(crate) max: usize,
}

impl Len {
    pub(crate) const ONE: Len = Len { min: 1, max: 1 };
    pub(crate) const NONE: Len = Len { min: 0, max: 0 };
    const ANY: Len = Len {
        min: 0,
        max: usize::MAX,
    };

    pub(crate) fn then(self, other: Len) -> Len {
        Len {
            min: self.min.saturating_add(other.min),
            max: self.max.saturating_add(other.max),
        }
    }

    fn or(self, other: Len) -> Len {
        Len {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    fn times(self, min: usize, max: usize) -> Len {
        Len {
            min: self.min.saturating_mul(min),
            max: if self.max == 0 {
                0
            } else {
                self.max.saturating_mul(max)
            },
        }
    }
}

/// `_`, `__` or `___`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Blank {
    One,
    Sequence,
    NullSequence,
}

/// Where the value of a missing `Optional` element comes from.
#[derive(Debug, Clone)]
pub(crate) enum Default {
    /// `p : value`.
    Value(Expr),
    /// `Optional[p]` as argument `position` (from 1) of a pattern
    /// `head[...]` with `count` arguments: the session's `Default` values,
    /// asked of the host.
    Lookup {
        head: SymbolId,
        position: usize,
        count: usize,
    },
}

/// An element of a sequence of patterns: an argument of a call, or of
/// `PatternSequence`.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub(crate) node: Node,
    /// How many elements `node` can match.
    pub(crate) len: Len,
    /// How many elements the items after this one can match together.
    pub(crate) rest: Len,
    /// In which order the lengths of `node` are tried.
    pub(crate) order: Order,
}

/// In which order the lengths of a sequence item, or of the repetitions
/// of a repeat, are tried.
///
/// As in Mathematica, `Longest[p]` and `Shortest[p]` order the item they
/// are, also inside a name, condition, test, repeat or alternative
/// (`x : Longest[__]`, `Longest[x__] | y_`), and they are the order of
/// every item and repeat inside `p` that has none of its own, down into
/// calls and `PatternSequence` (`Longest[f[x__, y__]]` takes `x` longest
/// first). The innermost one counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    /// Shortest first, Mathematica's default and `Shortest[p]`.
    Shortest,
    /// Longest first.
    Longest,
    /// An `Optional` element by default: present first, shortest first,
    /// then missing.
    Present,
}

/// The order `Longest` or `Shortest` gives `node`, if it has one of its
/// own.
fn extremum(node: &Node) -> Option<Order> {
    match node {
        Node::Longest(_) => Some(Order::Longest),
        Node::Shortest(_) => Some(Order::Shortest),
        Node::Named { pattern, .. }
        | Node::Condition { pattern, .. }
        | Node::PatternTest { pattern, .. }
        | Node::Optional { pattern, .. }
        | Node::Repeated { pattern, .. } => extremum(pattern),
        Node::Alternatives { alts, .. } => alts.iter().find_map(extremum),
        _ => None,
    }
}

/// The order of `node` as a sequence item, inside a `Longest` or
/// `Shortest` giving `scope`.
fn order(node: &Node, scope: Option<Order>) -> Order {
    extremum(node)
        .or(scope)
        .unwrap_or(if matches!(node, Node::Optional { .. }) {
            Order::Present
        } else {
            Order::Shortest
        })
}

/// The items of a sequence of patterns, inside a `Longest` or `Shortest`
/// giving `scope`.
fn items(nodes: Vec<Node>, scope: Option<Order>) -> Box<[Item]> {
    let mut rest = Len::NONE;
    let mut items: Vec<Item> = nodes
        .into_iter()
        .rev()
        .map(|node| {
            let len = node.len();
            let order = order(&node, scope);
            let item = Item {
                node,
                len,
                rest,
                order,
            };
            rest = len.then(rest);
            item
        })
        .collect();
    items.reverse();
    items.into_boxed_slice()
}

/// How many elements a sequence of items can match.
fn items_len(items: &[Item]) -> Len {
    items.first().map_or(Len::NONE, |i| i.len.then(i.rest))
}

/// A part of an analyzed pattern.
#[derive(Debug, Clone)]
pub(crate) enum Node {
    /// An expression with no pattern construct, or `Verbatim[e]`: matches
    /// what is `==` to it.
    Literal(Expr),
    /// `_h`, `__h`, `___h`; `head` is `None` for no head.
    Blank { kind: Blank, head: Option<Expr> },
    /// `name:p`: the value matched by `p`, kept in `slot`.
    Named { slot: usize, pattern: Box<Node> },
    /// `h[args]` with a pattern somewhere inside; `len` is how many
    /// arguments the call can have; `optional` when one of them is an
    /// `Optional` element, which a `OneIdentity` head matches in its own
    /// way.
    Call {
        head: Box<Node>,
        args: Box<[Item]>,
        len: Len,
        optional: bool,
    },
    /// `p1 | p2 | ...`; `named` when a pattern name appears in one of them.
    Alternatives { alts: Box<[Node]>, named: bool },
    /// `Except[c]`, or `Except[c, p]`: one element that `p` matches and `c`
    /// does not.
    Except {
        except: Box<Node>,
        pattern: Option<Box<Node>>,
    },
    /// `p /; test`; `slots` are the names of `p`, the only ones `test`
    /// sees, as in Mathematica.
    Condition {
        pattern: Box<Node>,
        test: Template,
        slots: Box<[usize]>,
    },
    /// `p ? test`.
    PatternTest { pattern: Box<Node>, test: Expr },
    /// `p : default`, or `Optional[p]` for the head's `Default`: an
    /// element `p` matches, or no element and the default. Only an argument
    /// of a call or of `PatternSequence` can be missing; elsewhere analysis
    /// keeps `p` alone, as Mathematica ignores the default there. `None`
    /// for `Optional[p]` without a `Default` to look up.
    Optional {
        pattern: Box<Node>,
        default: Option<Default>,
    },
    /// `p..`, `p...`: `min` to `max` repetitions of `p`, each of one
    /// element or more, their lengths tried in `order`; `named` when a
    /// pattern name appears in `p`.
    Repeated {
        pattern: Box<Node>,
        min: usize,
        max: usize,
        named: bool,
        order: Order,
    },
    /// `PatternSequence[p1, p2, ...]`.
    Sequence(Box<[Item]>),
    /// `Longest[p]`.
    Longest(Box<Node>),
    /// `Shortest[p]`.
    Shortest(Box<Node>),
}

impl Node {
    /// Calls `f` with each expression the node holds, each handle once.
    fn for_each_expr(&self, f: &mut dyn FnMut(&Expr)) {
        match self {
            Node::Literal(e) => f(e),
            Node::PatternTest { pattern, test } => {
                pattern.for_each_expr(f);
                f(test);
            }
            Node::Blank { head, .. } => {
                if let Some(h) = head {
                    f(h);
                }
            }
            Node::Named { pattern, .. }
            | Node::Longest(pattern)
            | Node::Shortest(pattern)
            | Node::Repeated { pattern, .. } => pattern.for_each_expr(f),
            Node::Call { head, args, .. } => {
                head.for_each_expr(f);
                args.iter().for_each(|a| a.node.for_each_expr(f));
            }
            Node::Sequence(items) => items.iter().for_each(|i| i.node.for_each_expr(f)),
            Node::Alternatives { alts, .. } => alts.iter().for_each(|a| a.for_each_expr(f)),
            Node::Except { except, pattern } => {
                except.for_each_expr(f);
                pattern.iter().for_each(|p| p.for_each_expr(f));
            }
            Node::Condition { pattern, test, .. } => {
                pattern.for_each_expr(f);
                test.for_each_expr(f);
            }
            Node::Optional { pattern, default } => {
                pattern.for_each_expr(f);
                if let Some(Default::Value(e)) = default {
                    f(e);
                }
            }
        }
    }

    /// How many elements of a sequence the node can match.
    pub(crate) fn len(&self) -> Len {
        match self {
            Node::Literal(_) | Node::Call { .. } | Node::Except { .. } => Len::ONE,
            Node::Blank { kind, .. } => match kind {
                Blank::One => Len::ONE,
                Blank::Sequence => Len {
                    min: 1,
                    max: usize::MAX,
                },
                Blank::NullSequence => Len::ANY,
            },
            Node::Named { pattern, .. }
            | Node::Condition { pattern, .. }
            | Node::PatternTest { pattern, .. }
            | Node::Longest(pattern)
            | Node::Shortest(pattern) => pattern.len(),
            Node::Alternatives { alts, .. } => alts
                .iter()
                .map(Node::len)
                .reduce(Len::or)
                .unwrap_or(Len::ONE),
            Node::Optional { pattern, .. } => Len {
                min: 0,
                ..pattern.len()
            },
            Node::Repeated {
                pattern, min, max, ..
            } => pattern.len().times(*min, *max),
            Node::Sequence(items) => items_len(items),
        }
    }
}

impl Pattern {
    /// Analyzes `pattern`.
    ///
    /// # Errors
    ///
    /// [`PatternError`] for the first malformed construct found, such as
    /// `Blank[1, 2]` or `Pattern[f[x], _]`.
    pub fn new(pattern: &Expr) -> Result<Pattern, PatternError> {
        Pattern::guarded(pattern, &|| true)
    }

    /// Analyzes `pattern`, as [`new`](Self::new) does, calling `room`
    /// before going one level deeper into it: `room` tells whether the
    /// stack has room for that, as the evaluator's stack check does. The
    /// analysis recurses once per level of the pattern (its literal parts
    /// excepted), so a pattern built deeper than the parser allows needs
    /// this.
    ///
    /// # Errors
    ///
    /// As [`new`](Self::new), and [`TooDeep`](PatternErrorKind::TooDeep)
    /// when `room` says no.
    pub fn guarded<R: Fn() -> bool + ?Sized>(
        pattern: &Expr,
        room: &R,
    ) -> Result<Pattern, PatternError> {
        let mut analysis = Analysis {
            room,
            names: Vec::new(),
            mixed: Vec::new(),
            patterns: 0,
            trace: Vec::new(),
            scope: None,
        };
        // Mathematica warns that a default at the top cannot be used
        // (`Optional::optloose`) and matches without it.
        let root = plain(analysis.node(pattern)?);
        if let Some(&name) = analysis.mixed.first() {
            return Err(PatternError::new(
                PatternErrorKind::MixedLength(name),
                pattern,
            ));
        }
        Ok(Pattern {
            expr: pattern.clone(),
            root,
            names: analysis.names.into_iter().map(|(name, _)| name).collect(),
        })
    }

    /// The pattern as written.
    pub fn expr(&self) -> &Expr {
        &self.expr
    }

    /// The pattern names, each once, in the order they first appear
    /// (heads before arguments). A match gives a value for each, in this
    /// order.
    pub fn names(&self) -> &[SymbolId] {
        &self.names
    }

    /// Calls `f` with each expression the pattern holds, each handle once:
    /// the expression it was made from and the parts of its analysis. An
    /// evaluator collecting temporary symbols compares what it finds with
    /// [`Expr::ref_count`] to tell what is held from elsewhere.
    pub fn for_each_expr(&self, f: &mut dyn FnMut(&Expr)) {
        f(&self.expr);
        self.root.for_each_expr(f);
    }

    /// Whether the pattern matches only expressions `==` to it: it contains
    /// no pattern construct, or only `Verbatim` and `HoldPattern`.
    pub fn is_literal(&self) -> bool {
        matches!(self.root, Node::Literal(_))
    }

    /// The one expression the pattern matches, when it is literal
    /// ([`is_literal`](Self::is_literal)): `f[1]` for `HoldPattern[f[1]]`.
    /// The evaluator keeps such definitions in a hash table by it.
    pub fn literal(&self) -> Option<&Expr> {
        match &self.root {
            Node::Literal(e) => Some(e),
            _ => None,
        }
    }

    /// The head `f` when the pattern is a call `f[...]` of a symbol,
    /// possibly named, with a condition or a test, or in `Except[c, p]`,
    /// `Longest` or `Shortest` (not among alternatives): if `f` is `Flat`,
    /// the pattern can match part of a call of `f` (see
    /// [`for_each_part_match`](Self::for_each_part_match)).
    pub fn part_head(&self) -> Option<SymbolId> {
        // Not stored: a larger `Pattern` makes a lookup among 100 000
        // literal definitions a third slower.
        part_call(&self.root).and_then(call_head)
    }
}

/// The call pattern `node` is, through the wrappers
/// [`Pattern::part_head`] looks through: a [`Node::Call`] with a literal
/// symbol head, or a literal call of a symbol.
pub(crate) fn part_call(node: &Node) -> Option<&Node> {
    match node {
        Node::Call { .. } | Node::Literal(_) => call_head(node).map(|_| node),
        Node::Named { pattern, .. }
        | Node::Condition { pattern, .. }
        | Node::PatternTest { pattern, .. }
        | Node::Longest(pattern)
        | Node::Shortest(pattern)
        | Node::Except {
            pattern: Some(pattern),
            ..
        } => part_call(pattern),
        _ => None,
    }
}

/// The symbol head of the call pattern or literal call `node`.
fn call_head(node: &Node) -> Option<SymbolId> {
    match node {
        Node::Call { head, .. } => match &**head {
            Node::Literal(h) => h.as_symbol(),
            _ => None,
        },
        Node::Literal(e) if matches!(e.kind(), ExprKind::Normal { .. }) => {
            e.head().and_then(Expr::as_symbol)
        }
        _ => None,
    }
}

/// Whether a name is bound by a plain blank, which tells whether it stands
/// for one element or a sequence (`Pattern::patv`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Unknown,
    One,
    Sequence,
}

struct Analysis<'r, R: ?Sized> {
    /// Whether the stack has room for one more level.
    room: &'r R,
    /// Each name with the shape of the plain blanks it was seen with.
    names: Vec<(SymbolId, Shape)>,
    /// Names seen with both shapes.
    mixed: Vec<SymbolId>,
    /// How many `Pattern` constructs were analyzed so far.
    patterns: usize,
    /// The slot of each `Pattern` construct analyzed so far, in order.
    trace: Vec<usize>,
    /// The order given by the innermost `Longest` or `Shortest` around the
    /// part being analyzed.
    scope: Option<Order>,
}

// The analysis recurses once per level of the pattern, so the functions on
// that path keep their stack frames small, as the parser's do: a pattern
// as deep as the parser allows (`rtm_lang::MAX_DEPTH`) must fit a 2 MiB
// thread in debug builds. `node` only dispatches, each construct has its
// own function, and sequences are analyzed by a plain loop.
impl<R: Fn() -> bool + ?Sized> Analysis<'_, R> {
    fn node(&mut self, e: &Expr) -> Result<Node, PatternError> {
        if !e.contains_pattern() {
            return Ok(Node::Literal(e.clone()));
        }
        if !(self.room)() {
            return Err(too_deep(e));
        }
        match e.kind() {
            ExprKind::Normal { head, args } => match e.pattern_construct() {
                Some(id) => self.construct(id, e, args),
                None => self.call(head, args),
            },
            // An association with a pattern among its rules matches as
            // `Association[rules...]`, as in Mathematica.
            ExprKind::Association(a) => {
                let rules = self.nodes(a.rules())?;
                let head = Node::Literal(Expr::symbol(system::Association));
                Ok(call(head, rules, self.scope))
            }
            _ => Ok(Node::Literal(e.clone())),
        }
    }

    /// The construct `e`, which is `id[args]`.
    fn construct(&mut self, id: SymbolId, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        match id {
            system::Blank | system::BlankSequence | system::BlankNullSequence => blank(id, e, args),
            system::Pattern => self.named(e, args),
            system::Optional => self.optional(e, args),
            system::Condition | system::PatternTest => self.tested(id, e, args),
            system::Alternatives => self.alternatives(args),
            system::Repeated | system::RepeatedNull => self.repeated(id, e, args),
            system::Except => self.except(e, args),
            system::Verbatim => {
                count(e, args, 1, 1)?;
                Ok(Node::Literal(args[0].clone()))
            }
            system::HoldPattern => {
                count(e, args, 1, 1)?;
                self.node(&args[0])
            }
            // Mathematica matches `PatternSequence[p]` as `p`: an
            // `Optional` in it takes the enclosing call's `Default`.
            system::PatternSequence if args.len() == 1 => self.node(&args[0]),
            system::PatternSequence => Ok(Node::Sequence(items(self.nodes(args)?, self.scope))),
            system::Longest | system::Shortest => self.extremum(id, e, args),
            _ => Err(PatternError::new(PatternErrorKind::Unavailable, e)),
        }
    }

    fn boxed(&mut self, e: &Expr) -> Result<Box<Node>, PatternError> {
        self.node(e).map(Box::new)
    }

    /// The pattern `e` of a `Pattern`, `PatternTest`, `Condition`,
    /// `Optional` or `Repeated` construct `outer`, which must not be an
    /// `Optional` (`General::patop`): `x:(_:1)`, `(x_:1)?test`, `(x_:1)..`.
    fn inner(&mut self, outer: &Expr, e: &Expr) -> Result<Box<Node>, PatternError> {
        let node = self.node(e)?;
        if matches!(node, Node::Optional { .. }) {
            return Err(PatternError::new(
                PatternErrorKind::OptionalPlacement,
                outer,
            ));
        }
        Ok(Box::new(node))
    }

    fn nodes(&mut self, es: &[Expr]) -> Result<Vec<Node>, PatternError> {
        let mut nodes = Vec::with_capacity(es.len());
        for e in es {
            nodes.push(self.node(e)?);
        }
        Ok(nodes)
    }

    fn call(&mut self, head: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        let head = plain(self.node(head)?);
        let mut args = self.nodes(args)?;
        // `Optional[p]` arguments of `f[...]` take `f`'s Default values.
        if let Node::Literal(h) = &head
            && let Some(head) = h.as_symbol()
        {
            let count = args.len();
            for (i, arg) in args.iter_mut().enumerate() {
                if let Some(default @ None) = missing_default(arg) {
                    *default = Some(Default::Lookup {
                        head,
                        position: i + 1,
                        count,
                    });
                }
            }
        }
        Ok(call(head, args, self.scope))
    }

    /// `Pattern[name, p]`.
    fn named(&mut self, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        count(e, args, 2, 2)?;
        let Some(name) = args[0].as_symbol() else {
            return Err(PatternError::new(PatternErrorKind::PatternName, e));
        };
        self.patterns += 1;
        let slot = self.name(name, &args[1]);
        self.trace.push(slot);
        Ok(Node::Named {
            slot,
            pattern: self.inner(e, &args[1])?,
        })
    }

    /// `Optional[p]`, `Optional[p, default]`.
    fn optional(&mut self, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        count(e, args, 1, 2)?;
        Ok(Node::Optional {
            pattern: self.inner(e, &args[0])?,
            default: args.get(1).cloned().map(Default::Value),
        })
    }

    /// `Condition[p, test]`, `PatternTest[p, test]`.
    fn tested(&mut self, id: SymbolId, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        count(e, args, 2, 2)?;
        let mark = self.trace.len();
        let pattern = self.inner(e, &args[0])?;
        let test = args[1].clone();
        Ok(if id == system::Condition {
            let mut slots = self.trace[mark..].to_vec();
            slots.sort_unstable();
            slots.dedup();
            let names: Vec<SymbolId> = slots.iter().map(|&s| self.names[s].0).collect();
            Node::Condition {
                pattern,
                test: Template::guarded(&test, &names, self.room)?,
                slots: slots.into_boxed_slice(),
            }
        } else {
            Node::PatternTest { pattern, test }
        })
    }

    fn alternatives(&mut self, args: &[Expr]) -> Result<Node, PatternError> {
        let before = self.patterns;
        let alts = self.nodes(args)?.into_iter().map(plain).collect();
        Ok(Node::Alternatives {
            alts,
            named: self.patterns > before,
        })
    }

    /// `Repeated[p]`, `RepeatedNull[p]`, with or without a count.
    fn repeated(&mut self, id: SymbolId, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        count(e, args, 1, 2)?;
        let least = usize::from(id == system::Repeated);
        let (min, max) = match args.get(1) {
            None => (least, usize::MAX),
            Some(spec) => repeat_count(spec, least, e)?,
        };
        let before = self.patterns;
        let pattern = self.inner(e, &args[0])?;
        let order = extremum(&pattern).or(self.scope).unwrap_or(Order::Shortest);
        Ok(Node::Repeated {
            pattern,
            min,
            max,
            named: self.patterns > before,
            order,
        })
    }

    /// `Except[c]`, `Except[c, p]`.
    fn except(&mut self, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        count(e, args, 1, 2)?;
        // Names inside the exception are never bound, but they still get
        // slots, so a match has a value for each name.
        let except = Box::new(plain(self.node(&args[0])?));
        let pattern = match args.get(1) {
            Some(p) => Some(Box::new(plain(self.node(p)?))),
            None => None,
        };
        // Except matches one element, so its pattern must be able to;
        // Mathematica allows `x_:0`, but not `PatternSequence[]`.
        if pattern.as_ref().is_some_and(|p| p.len().max != 1) {
            return Err(PatternError::new(PatternErrorKind::ExceptLength, e));
        }
        Ok(Node::Except { except, pattern })
    }

    /// `Longest[p]`, `Shortest[p]`. With a second argument, a priority,
    /// they are not available yet.
    fn extremum(&mut self, id: SymbolId, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        count(e, args, 1, 2)?;
        if args.len() == 2 {
            return Err(PatternError::new(PatternErrorKind::Unavailable, e));
        }
        let longest = id == system::Longest;
        let outer = self.scope;
        self.scope = Some(if longest {
            Order::Longest
        } else {
            Order::Shortest
        });
        let p = self.boxed(&args[0]);
        self.scope = outer;
        let p = p?;
        Ok(if longest {
            Node::Longest(p)
        } else {
            Node::Shortest(p)
        })
    }

    /// The slot of `name`, which stands for what `pattern` matches.
    fn name(&mut self, name: SymbolId, pattern: &Expr) -> usize {
        let shape = if pattern.has_head(system::Blank) {
            Shape::One
        } else if pattern.has_head(system::BlankSequence)
            || pattern.has_head(system::BlankNullSequence)
        {
            Shape::Sequence
        } else {
            Shape::Unknown
        };
        if let Some(slot) = self.names.iter().position(|&(n, _)| n == name) {
            let seen = &mut self.names[slot].1;
            match (*seen, shape) {
                (Shape::Unknown, _) => *seen = shape,
                (_, Shape::Unknown) => {}
                (a, b) if a != b && !self.mixed.contains(&name) => self.mixed.push(name),
                _ => {}
            }
            slot
        } else {
            self.names.push((name, shape));
            self.names.len() - 1
        }
    }
}

/// The error for running out of room at `e`, out of the way of the
/// analysis' frames.
#[cold]
#[inline(never)]
fn too_deep(e: &Expr) -> PatternError {
    PatternError::new(PatternErrorKind::TooDeep, e)
}

/// `node` where an element cannot be missing: an `Optional` is its pattern.
fn plain(node: Node) -> Node {
    match node {
        Node::Optional { pattern, .. } => *pattern,
        node => node,
    }
}

/// The default of `node` if it is an `Optional`, directly or under
/// `Longest` or `Shortest`.
fn missing_default(node: &mut Node) -> Option<&mut Option<Default>> {
    match node {
        Node::Optional { default, .. } => Some(default),
        Node::Longest(p) | Node::Shortest(p) => missing_default(p),
        _ => None,
    }
}

/// Checks that the construct `e` has `min` to `max` arguments `args`.
fn count(e: &Expr, args: &[Expr], min: usize, max: usize) -> Result<(), PatternError> {
    if (min..=max).contains(&args.len()) {
        Ok(())
    } else {
        let kind = PatternErrorKind::ArgumentCount {
            given: args.len(),
            min,
            max,
        };
        Err(PatternError::new(kind, e))
    }
}

/// `Blank[]`, `BlankSequence[h]`, ...
fn blank(id: SymbolId, e: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
    count(e, args, 0, 1)?;
    let kind = match id {
        system::Blank => Blank::One,
        system::BlankSequence => Blank::Sequence,
        _ => Blank::NullSequence,
    };
    Ok(Node::Blank {
        kind,
        head: args.first().cloned(),
    })
}

fn call(head: Node, args: Vec<Node>, scope: Option<Order>) -> Node {
    let args = items(args, scope);
    let len = items_len(&args);
    let optional = args.iter().any(|item| is_optional(&item.node));
    Node::Call {
        head: Box::new(head),
        args,
        len,
        optional,
    }
}

/// Whether the sequence item `node` is an `Optional` element, which can be
/// missing and take a default: directly or under `Longest` or `Shortest`.
pub(crate) fn is_optional(node: &Node) -> bool {
    match node {
        Node::Optional { .. } => true,
        Node::Longest(p) | Node::Shortest(p) => is_optional(p),
        _ => false,
    }
}

/// The `{min, max}` of the count `spec` of a `Repeated` (`least` is 1) or
/// `RepeatedNull` (`least` is 0) construct `e`: `n` for `least` to `n`,
/// `{n}` for exactly `n`, `{min, max}`, with `Infinity` for no maximum.
fn repeat_count(spec: &Expr, least: usize, e: &Expr) -> Result<(usize, usize), PatternError> {
    let range = || PatternError::new(PatternErrorKind::RepeatedRange, e);
    let bound = |b: &Expr| -> Result<usize, PatternError> {
        if is_infinity(b) {
            return Ok(usize::MAX);
        }
        b.as_number()
            .and_then(|n| n.as_integer())
            .and_then(|n| n.to_i64())
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(range)
    };
    let (min, max) = if spec.has_head(system::List) {
        match spec.args() {
            [n] => {
                let n = bound(n)?;
                (n, n)
            }
            [min, max] => (bound(min)?, bound(max)?),
            _ => return Err(range()),
        }
    } else {
        (least, bound(spec)?)
    };
    if min == usize::MAX || min > max {
        return Err(PatternError::new(PatternErrorKind::RepeatedOrder, e));
    }
    Ok((min, max))
}

/// `Infinity`, written or evaluated (`DirectedInfinity[1]`).
fn is_infinity(e: &Expr) -> bool {
    e.is_symbol(system::Infinity)
        || (e.has_head(system::DirectedInfinity)
            && matches!(e.args(), [one] if one.as_number().is_some_and(|n| n.is_one())))
}

#[cfg(test)]
pub(crate) mod tests;
