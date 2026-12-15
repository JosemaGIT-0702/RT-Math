// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Patterns analyzed for matching.

use rtm_core::{Expr, ExprKind, SymbolId, system};

use crate::error::{PatternError, PatternErrorKind};

/// A pattern, analyzed once for matching (RFC 0007, "Pattern matching").
///
/// Analysis checks every construct ([`PatternError`]), gives each pattern
/// name a slot for its value, and records how many elements each part can
/// match, so that matching can skip what cannot fit. Parts without a
/// pattern construct ([`Expr::contains_pattern`]) are kept whole and
/// compared with `==`.
///
/// `HoldPattern[p]` is analyzed as `p` and `Verbatim[e]` as the literal
/// `e`: they only matter to evaluation, which has happened by now.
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
    const ONE: Len = Len { min: 1, max: 1 };
    const ANY: Len = Len {
        min: 0,
        max: usize::MAX,
    };

    fn then(self, other: Len) -> Len {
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

/// A part of an analyzed pattern.
#[derive(Debug, Clone)]
#[allow(dead_code, reason = "read by the matcher, Phase 2 step 4b")]
pub(crate) enum Node {
    /// An expression with no pattern construct, or `Verbatim[e]`: matches
    /// what is `==` to it.
    Literal(Expr),
    /// `_h`, `__h`, `___h`; `head` is `None` for no head.
    Blank { kind: Blank, head: Option<Expr> },
    /// `name:p`: the value matched by `p`, kept in `slot`.
    Named { slot: usize, pattern: Box<Node> },
    /// `h[args]` with a pattern somewhere inside; `len` is how many
    /// arguments the call can have.
    Call {
        head: Box<Node>,
        args: Box<[Node]>,
        len: Len,
    },
    /// `p1 | p2 | ...`.
    Alternatives(Box<[Node]>),
    /// `Except[c]`, or `Except[c, p]`: anything `p` matches that `c` does
    /// not.
    Except {
        except: Box<Node>,
        pattern: Option<Box<Node>>,
    },
    /// `p /; test`.
    Condition { pattern: Box<Node>, test: Expr },
    /// `p ? test`.
    PatternTest { pattern: Box<Node>, test: Expr },
    /// `p : default`, or `Optional[p]` for the head's `Default`.
    Optional {
        pattern: Box<Node>,
        default: Option<Expr>,
    },
    /// `p..`, `p...` and their counts.
    Repeated {
        pattern: Box<Node>,
        min: usize,
        max: usize,
    },
    /// `PatternSequence[p1, p2, ...]`.
    Sequence(Box<[Node]>),
    /// `Longest[p]`.
    Longest(Box<Node>),
    /// `Shortest[p]`.
    Shortest(Box<Node>),
}

impl Node {
    /// How many elements of a sequence the node can match.
    pub(crate) fn len(&self) -> Len {
        match self {
            Node::Literal(_) | Node::Call { .. } => Len::ONE,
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
            Node::Alternatives(ps) => ps.iter().map(Node::len).reduce(Len::or).unwrap_or(Len::ONE),
            Node::Except { pattern, .. } => pattern.as_ref().map_or(Len::ONE, |p| p.len()),
            Node::Optional { pattern, .. } => Len {
                min: 0,
                ..pattern.len()
            },
            Node::Repeated { pattern, min, max } => pattern.len().times(*min, *max),
            Node::Sequence(ps) => ps
                .iter()
                .map(Node::len)
                .fold(Len { min: 0, max: 0 }, Len::then),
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
        let mut analysis = Analysis::default();
        let root = analysis.node(pattern)?;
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

    /// Whether the pattern matches only expressions `==` to it: it contains
    /// no pattern construct, or only `Verbatim` and `HoldPattern`.
    pub fn is_literal(&self) -> bool {
        matches!(self.root, Node::Literal(_))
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

#[derive(Default)]
struct Analysis {
    /// Each name with the shape of the plain blanks it was seen with.
    names: Vec<(SymbolId, Shape)>,
    /// Names seen with both shapes.
    mixed: Vec<SymbolId>,
}

impl Analysis {
    fn node(&mut self, e: &Expr) -> Result<Node, PatternError> {
        if !e.contains_pattern() {
            return Ok(Node::Literal(e.clone()));
        }
        let (head, args) = match e.kind() {
            ExprKind::Normal { head, args } => (head, args),
            // An association with a pattern among its rules matches as
            // `Association[rules...]`, as in Mathematica.
            ExprKind::Association(a) => {
                let rules = a
                    .rules()
                    .iter()
                    .map(|r| self.node(r))
                    .collect::<Result<_, _>>()?;
                return Ok(call(
                    Node::Literal(Expr::symbol(system::Association)),
                    rules,
                ));
            }
            _ => return Ok(Node::Literal(e.clone())),
        };
        let Some(id) = head.as_symbol() else {
            return self.call(head, args);
        };
        let count = |min: usize, max: usize| {
            if (min..=max).contains(&args.len()) {
                Ok(())
            } else {
                Err(PatternError::new(
                    PatternErrorKind::ArgumentCount {
                        given: args.len(),
                        min,
                        max,
                    },
                    e,
                ))
            }
        };
        let boxed = |this: &mut Analysis, e: &Expr| this.node(e).map(Box::new);
        Ok(match id {
            system::Blank | system::BlankSequence | system::BlankNullSequence => {
                count(0, 1)?;
                let kind = match id {
                    system::Blank => Blank::One,
                    system::BlankSequence => Blank::Sequence,
                    _ => Blank::NullSequence,
                };
                Node::Blank {
                    kind,
                    head: args.first().cloned(),
                }
            }
            system::Pattern => {
                count(2, 2)?;
                let Some(name) = args[0].as_symbol() else {
                    return Err(PatternError::new(PatternErrorKind::PatternName, e));
                };
                let slot = self.name(name, &args[1]);
                Node::Named {
                    slot,
                    pattern: boxed(self, &args[1])?,
                }
            }
            system::Optional => {
                count(1, 2)?;
                Node::Optional {
                    pattern: boxed(self, &args[0])?,
                    default: args.get(1).cloned(),
                }
            }
            system::Condition => {
                count(2, 2)?;
                Node::Condition {
                    pattern: boxed(self, &args[0])?,
                    test: args[1].clone(),
                }
            }
            system::PatternTest => {
                count(2, 2)?;
                Node::PatternTest {
                    pattern: boxed(self, &args[0])?,
                    test: args[1].clone(),
                }
            }
            system::Alternatives => Node::Alternatives(self.nodes(args)?),
            system::Repeated | system::RepeatedNull => {
                count(1, 2)?;
                let least = usize::from(id == system::Repeated);
                let (min, max) = match args.get(1) {
                    None => (least, usize::MAX),
                    Some(spec) => repeat_count(spec, least, e)?,
                };
                Node::Repeated {
                    pattern: boxed(self, &args[0])?,
                    min,
                    max,
                }
            }
            system::Except => {
                count(1, 2)?;
                // Names inside the exception are never bound, but they
                // still get slots, so a match has a value for each name.
                Node::Except {
                    except: boxed(self, &args[0])?,
                    pattern: args.get(1).map(|p| boxed(self, p)).transpose()?,
                }
            }
            system::Verbatim => {
                count(1, 1)?;
                Node::Literal(args[0].clone())
            }
            system::HoldPattern => {
                count(1, 1)?;
                self.node(&args[0])?
            }
            system::PatternSequence => Node::Sequence(self.nodes(args)?),
            // The second argument of Longest and Shortest, a priority, is
            // not used.
            system::Longest => {
                count(1, 2)?;
                Node::Longest(boxed(self, &args[0])?)
            }
            system::Shortest => {
                count(1, 2)?;
                Node::Shortest(boxed(self, &args[0])?)
            }
            system::OrderlessPatternSequence | system::KeyValuePattern => {
                return Err(PatternError::new(PatternErrorKind::Unavailable, e));
            }
            _ => self.call(head, args)?,
        })
    }

    fn nodes(&mut self, es: &[Expr]) -> Result<Box<[Node]>, PatternError> {
        es.iter().map(|e| self.node(e)).collect()
    }

    fn call(&mut self, head: &Expr, args: &[Expr]) -> Result<Node, PatternError> {
        let head = self.node(head)?;
        let args = self.nodes(args)?;
        Ok(call(head, args))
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

fn call(head: Node, args: Box<[Node]>) -> Node {
    let len = args
        .iter()
        .map(Node::len)
        .fold(Len { min: 0, max: 0 }, Len::then);
    Node::Call {
        head: Box::new(head),
        args,
        len,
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
mod tests;
