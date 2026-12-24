// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Putting the values of pattern names into an expression, such as the
//! right side of a rule.

use std::collections::HashMap;

use rtm_core::{Expr, ExprKind, SymbolId, system};

use crate::Bindings;
use crate::error::{PatternError, PatternErrorKind};

/// An expression with pattern names to replace by their values, prepared
/// once, such as the right side of a rule `lhs :> rhs` for the names of
/// `lhs`.
///
/// [`instantiate`](Template::instantiate) replaces each name with the
/// value a match gave it, as Mathematica does:
///
/// - A sequence value is spliced into the arguments it stands among, even
///   in held ones: `f[x__] :> HoldComplete[g[x]]` on `f[a, b]` gives
///   `HoldComplete[g[a, b]]`. A name without a value (an alternative that
///   was not used) leaves nothing. A name the bindings do not show, such
///   as one outside a condition's pattern, stays as it is.
/// - Where it cannot be spliced, as a head or as the whole expression, a
///   value of one element is that element and any other is
///   `Sequence[...]`.
/// - Names are replaced everywhere, held parts, patterns and the variables
///   of scoping constructs included: `f[x_] :> Function[x, x]` on `f[1]`
///   gives `Function[1, 1]`.
/// - The local variables of a scoping construct whose body contains a
///   pattern name are renamed with a `$` at the end, so that no value
///   inserted can be captured by them: `f[x_] :> Function[y, x + y]` on
///   `f[y]` gives `Function[y$, y + y$]`. The constructs are `Function`,
///   `With`, `Module` and `Compile`, whose body is their second argument,
///   and the rules and assignments `->`, `:>`, `=`, `:=`, `^=`, `^:=`,
///   `/: =` and `/: :=`, whose local variables are the pattern names of
///   their left side and whose body is their right side with the
///   conditions of the left. Renaming depends only on the expression and
///   the names, so it is done here, once.
#[derive(Debug, Clone)]
pub struct Template {
    expr: Expr,
    /// The names, as symbols, for those the bindings do not show.
    names: Box<[Expr]>,
    root: Node,
}

/// A part of a template.
#[derive(Debug, Clone)]
enum Node {
    /// A part without pattern names, kept whole.
    Fixed(Expr),
    /// The name in this slot of the template's names.
    Name(usize),
    /// A normal expression with names inside.
    Call { head: Box<Node>, args: Box<[Node]> },
    /// An association with names inside its rules.
    Association(Box<[Node]>),
}

impl Template {
    /// Prepares `expr` for putting in the values of `names`, the names of
    /// a pattern ([`Pattern::names`](crate::Pattern::names)).
    pub fn new(expr: &Expr, names: &[SymbolId]) -> Template {
        Template::guarded(expr, names, &|| true).expect("room without limit")
    }

    /// Prepares `expr` as [`new`](Self::new) does, calling `room` before
    /// going one level deeper into it (see
    /// [`Pattern::guarded`](crate::Pattern::guarded)).
    ///
    /// # Errors
    ///
    /// [`TooDeep`](PatternErrorKind::TooDeep), about `expr`, when `room`
    /// says no.
    pub fn guarded<R: Fn() -> bool + ?Sized>(
        expr: &Expr,
        names: &[SymbolId],
        room: &R,
    ) -> Result<Template, PatternError> {
        if names.is_empty() {
            return Ok(Template {
                expr: expr.clone(),
                names: Box::new([]),
                root: Node::Fixed(expr.clone()),
            });
        }
        let deep = |_| PatternError::new(PatternErrorKind::TooDeep, expr);
        let renamed = renamed(expr, names, false, room)
            .map_err(deep)?
            .unwrap_or_else(|| expr.clone());
        Ok(Template {
            expr: expr.clone(),
            names: names.iter().map(|&n| Expr::symbol(n)).collect(),
            root: node(&renamed, names, room).map_err(deep)?,
        })
    }

    /// Prepares `expr`, the body of a function whose parameters are
    /// `names`, for putting in their values, as Mathematica's `Function`
    /// does: as [`guarded`](Self::guarded) does, except that a scoping
    /// construct with one of `names` among its local variables keeps that
    /// name as it is, all through (`Function[x, Function[x, x]][1]` is
    /// `Function[x, x]`), where the names of a rule are put in everywhere.
    ///
    /// # Errors
    ///
    /// [`TooDeep`](PatternErrorKind::TooDeep), about `expr`, when `room`
    /// says no.
    pub fn scoped<R: Fn() -> bool + ?Sized>(
        expr: &Expr,
        names: &[SymbolId],
        room: &R,
    ) -> Result<Template, PatternError> {
        if names.is_empty() {
            return Template::guarded(expr, names, room);
        }
        let deep = |_| PatternError::new(PatternErrorKind::TooDeep, expr);
        let renamed = renamed(expr, names, true, room)
            .map_err(deep)?
            .unwrap_or_else(|| expr.clone());
        let hidden = vec![false; names.len()];
        Ok(Template {
            expr: expr.clone(),
            names: names.iter().map(|&n| Expr::symbol(n)).collect(),
            root: scoped_node(&renamed, names, &hidden, room).map_err(deep)?,
        })
    }

    /// The expression with `values[i]` put in for the `i`-th name, each
    /// value as it is (a `Sequence` too), calling `room` before going one
    /// level deeper; `None` when `room` says no.
    ///
    /// # Panics
    ///
    /// If there are fewer values than names.
    pub fn instantiate_values<R: Fn() -> bool + ?Sized>(
        &self,
        values: &[Expr],
        room: &R,
    ) -> Option<Expr> {
        assert!(values.len() >= self.names.len(), "a value for each name");
        let value = |slot: usize| -> &[Expr] { core::slice::from_ref(&values[slot]) };
        whole(&self.root, &value, room).ok()
    }

    /// The expression the template was made from.
    pub fn expr(&self) -> &Expr {
        &self.expr
    }

    /// The expression with the values of `bindings` put in.
    ///
    /// `bindings` normally come from matching the pattern whose names the
    /// template was made for.
    pub fn instantiate(&self, bindings: &Bindings<'_>) -> Expr {
        self.instantiate_guarded(bindings, &|| true)
            .expect("room without limit")
    }

    /// The expression with the values of `bindings` put in, as
    /// [`instantiate`](Self::instantiate) gives it, calling `room` before
    /// going one level deeper (see
    /// [`Pattern::guarded`](crate::Pattern::guarded)); `None` when `room`
    /// says no.
    pub fn instantiate_guarded<R: Fn() -> bool + ?Sized>(
        &self,
        bindings: &Bindings<'_>,
        room: &R,
    ) -> Option<Expr> {
        let value = |slot: usize| -> &[Expr] {
            let name = &self.names[slot];
            match bindings.lookup(name.as_symbol().expect("a name is a symbol")) {
                Some(value) => value.unwrap_or_default(),
                None => std::slice::from_ref(name),
            }
        };
        whole(&self.root, &value, room).ok()
    }

    /// Whether the template has no pattern names, so that instantiating
    /// it gives the expression it was made from.
    pub fn is_fixed(&self) -> bool {
        matches!(self.root, Node::Fixed(_))
    }
}

/// `expr` with the values of `bindings` put in: a [`Template`] made and
/// used once.
pub fn substitute(expr: &Expr, bindings: &Bindings<'_>) -> Expr {
    let names: Vec<SymbolId> = bindings.iter().map(|(name, _)| name).collect();
    Template::new(expr, &names).instantiate(bindings)
}

/// Ran out of room on the stack.
#[derive(Debug)]
struct Deep;

/// `f` of each of `xs`, in a vector of the exact size (collecting into a
/// `Result` would not know it).
fn each<T>(xs: &[Expr], mut f: impl FnMut(&Expr) -> Result<T, Deep>) -> Result<Vec<T>, Deep> {
    let mut out = Vec::with_capacity(xs.len());
    for x in xs {
        out.push(f(x)?);
    }
    Ok(out)
}

/// Checks `room` before going one level deeper.
fn enter<R: Fn() -> bool + ?Sized>(room: &R) -> Result<(), Deep> {
    if room() { Ok(()) } else { Err(Deep) }
}

/// The template node of `e`, for the names `names`.
fn node<R: Fn() -> bool + ?Sized>(e: &Expr, names: &[SymbolId], room: &R) -> Result<Node, Deep> {
    Ok(match e.kind() {
        ExprKind::Symbol(id) => match names.iter().position(|&n| n == id) {
            Some(slot) => Node::Name(slot),
            None => Node::Fixed(e.clone()),
        },
        ExprKind::Normal { head, args } => {
            enter(room)?;
            let head = node(head, names, room)?;
            let args = each(args, |a| node(a, names, room))?.into_boxed_slice();
            if matches!(head, Node::Fixed(_)) && args.iter().all(|a| matches!(a, Node::Fixed(_))) {
                Node::Fixed(e.clone())
            } else {
                Node::Call {
                    head: Box::new(head),
                    args,
                }
            }
        }
        ExprKind::Association(a) => {
            enter(room)?;
            let rules = each(a.rules(), |r| node(r, names, room))?.into_boxed_slice();
            if rules.iter().all(|r| matches!(r, Node::Fixed(_))) {
                Node::Fixed(e.clone())
            } else {
                Node::Association(rules)
            }
        }
        ExprKind::Number(_) | ExprKind::String(_) => Node::Fixed(e.clone()),
    })
}

/// The template node of `e` for [`Template::scoped`]: the names not
/// `hidden`, which a scoping construct that has them as local variables
/// hides from all of itself.
fn scoped_node<R: Fn() -> bool + ?Sized>(
    e: &Expr,
    names: &[SymbolId],
    hidden: &[bool],
    room: &R,
) -> Result<Node, Deep> {
    Ok(match e.kind() {
        ExprKind::Symbol(id) => match names.iter().zip(hidden).position(|(&n, &h)| n == id && !h) {
            Some(slot) => Node::Name(slot),
            None => Node::Fixed(e.clone()),
        },
        ExprKind::Normal { head, args } => {
            enter(room)?;
            let mut inner: Option<Vec<bool>> = None;
            if let Some(id) = head.as_symbol()
                && let Some((vars, _)) = locals(id, args, room)?
            {
                for (i, n) in names.iter().enumerate() {
                    if !hidden[i] && vars.contains(n) {
                        inner.get_or_insert_with(|| hidden.to_vec())[i] = true;
                    }
                }
            }
            let hidden = inner.as_deref().unwrap_or(hidden);
            if hidden.iter().all(|&h| h) {
                return Ok(Node::Fixed(e.clone()));
            }
            let head = scoped_node(head, names, hidden, room)?;
            let args = each(args, |a| scoped_node(a, names, hidden, room))?.into_boxed_slice();
            if matches!(head, Node::Fixed(_)) && args.iter().all(|a| matches!(a, Node::Fixed(_))) {
                Node::Fixed(e.clone())
            } else {
                Node::Call {
                    head: Box::new(head),
                    args,
                }
            }
        }
        ExprKind::Association(a) => {
            enter(room)?;
            let rules =
                each(a.rules(), |r| scoped_node(r, names, hidden, room))?.into_boxed_slice();
            if rules.iter().all(|r| matches!(r, Node::Fixed(_))) {
                Node::Fixed(e.clone())
            } else {
                Node::Association(rules)
            }
        }
        ExprKind::Number(_) | ExprKind::String(_) => Node::Fixed(e.clone()),
    })
}

/// `node` with values put in, where it stands alone: the whole template or
/// a head.
fn whole<'v, R: Fn() -> bool + ?Sized>(
    node: &Node,
    value: &impl Fn(usize) -> &'v [Expr],
    room: &R,
) -> Result<Expr, Deep> {
    Ok(match node {
        Node::Name(slot) => match value(*slot) {
            [one] => one.clone(),
            many => Expr::normal(system::Sequence, many.iter().cloned()),
        },
        Node::Fixed(e) => e.clone(),
        Node::Call { head, args } => call(head, args, value, room)?,
        Node::Association(_) => {
            let mut out = Vec::with_capacity(1);
            spliced(node, value, &mut out, room)?;
            out.pop()
                .unwrap_or_else(|| Expr::normal(system::Sequence, []))
        }
    })
}

/// The call `head[args...]` with values put in.
fn call<'v, R: Fn() -> bool + ?Sized>(
    head: &Node,
    args: &[Node],
    value: &impl Fn(usize) -> &'v [Expr],
    room: &R,
) -> Result<Expr, Deep> {
    enter(room)?;
    let head = whole(head, value, room)?;
    let mut items = Vec::with_capacity(args.len());
    for a in args {
        spliced(a, value, &mut items, room)?;
    }
    Ok(Expr::normal(head, items))
}

/// Pushes `node` with values put in onto `out`, splicing sequences.
fn spliced<'v, R: Fn() -> bool + ?Sized>(
    node: &Node,
    value: &impl Fn(usize) -> &'v [Expr],
    out: &mut Vec<Expr>,
    room: &R,
) -> Result<(), Deep> {
    match node {
        Node::Fixed(e) => out.push(e.clone()),
        Node::Name(slot) => out.extend(value(*slot).iter().cloned()),
        Node::Call { head, args } => out.push(call(head, args, value, room)?),
        Node::Association(rules) => {
            enter(room)?;
            let mut items = Vec::with_capacity(rules.len());
            for r in rules {
                spliced(r, value, &mut items, room)?;
            }
            // A value that is not a rule leaves the call unevaluated.
            let a = Expr::association(items.iter().cloned())
                .unwrap_or_else(|_| Expr::normal(system::Association, items));
            out.push(a);
        }
    }
    Ok(())
}

/// `e` with the local variables of its scoping constructs renamed where
/// their body contains one of `names` (see [`Template`]); `None` when
/// nothing is renamed. Only the bodies of scoping constructs are searched
/// for `names`, so that the walk stays linear.
fn renamed<R: Fn() -> bool + ?Sized>(
    e: &Expr,
    names: &[SymbolId],
    scoped: bool,
    room: &R,
) -> Result<Option<Expr>, Deep> {
    let (head, args) = match e.kind() {
        ExprKind::Normal { head, args } => (head, args),
        ExprKind::Association(a) => {
            enter(room)?;
            let Some(rules) = each_renamed(a.rules(), names, scoped, room)? else {
                return Ok(None);
            };
            return Ok(Some(Expr::association(rules).unwrap_or_else(|_| e.clone())));
        }
        _ => return Ok(None),
    };
    enter(room)?;
    // Rename this construct's variables first, then look inside, where
    // nested constructs may rename their own.
    if let Some(id) = head.as_symbol()
        && let Some((vars, bodies)) = locals(id, args, room)?
    {
        // Scoped, a name that is one of the construct's variables is not
        // put in inside it, so it neither counts nor is looked for.
        let visible: Vec<SymbolId>;
        let names = if scoped && names.iter().any(|n| vars.contains(n)) {
            visible = names
                .iter()
                .copied()
                .filter(|n| !vars.contains(n))
                .collect();
            if visible.is_empty() {
                return Ok(None);
            }
            &visible[..]
        } else {
            names
        };
        let vars: Vec<SymbolId> = vars.into_iter().filter(|v| !names.contains(v)).collect();
        if !vars.is_empty() && any_mentions(&bodies, names, room)? {
            let map: HashMap<SymbolId, Expr> = vars
                .into_iter()
                .filter_map(|v| Some((v, Expr::symbol(dollar(v)?))))
                .collect();
            let e = replaced(e, &map, room)?;
            return Ok(Some(
                children_renamed(&e, names, scoped, room)?.unwrap_or(e),
            ));
        }
        return children_renamed(e, names, scoped, room);
    }
    children_renamed(e, names, scoped, room)
}

/// `e` with its head and arguments [`renamed`]; `None` when nothing is.
fn children_renamed<R: Fn() -> bool + ?Sized>(
    e: &Expr,
    names: &[SymbolId],
    scoped: bool,
    room: &R,
) -> Result<Option<Expr>, Deep> {
    let (Some(head), args) = (e.head(), e.args()) else {
        return Ok(None);
    };
    let new_head = renamed(head, names, scoped, room)?;
    let new_args = each_renamed(args, names, scoped, room)?;
    if new_head.is_none() && new_args.is_none() {
        return Ok(None);
    }
    Ok(Some(Expr::normal(
        new_head.unwrap_or_else(|| head.clone()),
        new_args.unwrap_or_else(|| args.to_vec()),
    )))
}

/// `es`, each [`renamed`]; `None` when none is.
fn each_renamed<R: Fn() -> bool + ?Sized>(
    es: &[Expr],
    names: &[SymbolId],
    scoped: bool,
    room: &R,
) -> Result<Option<Vec<Expr>>, Deep> {
    let mut out: Option<Vec<Expr>> = None;
    for (i, e) in es.iter().enumerate() {
        if let Some(new) = renamed(e, names, scoped, room)? {
            out.get_or_insert_with(|| es.to_vec())[i] = new;
        }
    }
    Ok(out)
}

/// The local variables and the bodies of the scoping construct `id[args]`;
/// `None` if it is not one.
#[expect(clippy::type_complexity, reason = "a private helper")]
fn locals<'e, R: Fn() -> bool + ?Sized>(
    id: SymbolId,
    args: &'e [Expr],
    room: &R,
) -> Result<Option<(Vec<SymbolId>, Vec<&'e Expr>)>, Deep> {
    Ok(match (id, args) {
        (system::Function, [vars, body, ..]) => {
            // `Function[Null, body, attributes]` has only slots.
            let vars = if vars.has_head(system::List) {
                vars.args().iter().filter_map(Expr::as_symbol).collect()
            } else {
                vars.as_symbol()
                    .filter(|&v| v != system::Null)
                    .into_iter()
                    .collect()
            };
            Some((vars, vec![body]))
        }
        (system::With | system::Module | system::Compile, [vars, body, ..])
            if vars.has_head(system::List) =>
        {
            // `x`, `x = init`, and Compile's `{x, _Real}`.
            let vars = vars
                .args()
                .iter()
                .filter_map(|v| match v.as_symbol() {
                    Some(id) => Some(id),
                    None if v.has_head(system::Set) || v.has_head(system::List) => {
                        v.args().first().and_then(Expr::as_symbol)
                    }
                    None => None,
                })
                .collect();
            Some((vars, vec![body]))
        }
        (
            system::Rule
            | system::RuleDelayed
            | system::Set
            | system::SetDelayed
            | system::UpSet
            | system::UpSetDelayed,
            [lhs, rhs],
        )
        | (system::TagSet | system::TagSetDelayed, [_, lhs, rhs]) => {
            let mut vars = Vec::new();
            let mut bodies = Vec::new();
            pattern_parts(lhs, &mut vars, &mut bodies, room)?;
            // Without variables the bodies do not matter.
            if !vars.is_empty() {
                bodies.push(rhs);
            }
            Some((vars, bodies))
        }
        _ => None,
    })
}

/// Collects the pattern names in `lhs` into `vars` and the tests of its
/// conditions into `bodies`.
fn pattern_parts<'e, R: Fn() -> bool + ?Sized>(
    lhs: &'e Expr,
    vars: &mut Vec<SymbolId>,
    bodies: &mut Vec<&'e Expr>,
    room: &R,
) -> Result<(), Deep> {
    let ExprKind::Normal { head, args } = lhs.kind() else {
        return Ok(());
    };
    enter(room)?;
    if head.is_symbol(system::Pattern)
        && let Some(name) = args.first().and_then(Expr::as_symbol)
        && !vars.contains(&name)
    {
        vars.push(name);
    }
    if head.is_symbol(system::Condition)
        && let [p, test] = args
    {
        bodies.push(test);
        return pattern_parts(p, vars, bodies, room);
    }
    pattern_parts(head, vars, bodies, room)?;
    for a in args {
        pattern_parts(a, vars, bodies, room)?;
    }
    Ok(())
}

/// Whether one of `names` appears in `e`, heads included.
fn mentions<R: Fn() -> bool + ?Sized>(
    e: &Expr,
    names: &[SymbolId],
    room: &R,
) -> Result<bool, Deep> {
    Ok(match e.kind() {
        ExprKind::Symbol(id) => names.contains(&id),
        ExprKind::Normal { head, args } => {
            enter(room)?;
            mentions(head, names, room)? || any_mentions(args, names, room)?
        }
        ExprKind::Association(a) => {
            enter(room)?;
            any_mentions(a.rules(), names, room)?
        }
        ExprKind::Number(_) | ExprKind::String(_) => false,
    })
}

/// Whether one of `names` appears in one of `es`.
fn any_mentions<R: Fn() -> bool + ?Sized>(
    es: &[impl core::borrow::Borrow<Expr>],
    names: &[SymbolId],
    room: &R,
) -> Result<bool, Deep> {
    for e in es {
        if mentions(e.borrow(), names, room)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `e` with each symbol in `map` replaced, everywhere.
fn replaced<R: Fn() -> bool + ?Sized>(
    e: &Expr,
    map: &HashMap<SymbolId, Expr>,
    room: &R,
) -> Result<Expr, Deep> {
    Ok(match e.kind() {
        ExprKind::Symbol(id) => map.get(&id).cloned().unwrap_or_else(|| e.clone()),
        ExprKind::Normal { head, args } => {
            enter(room)?;
            let head = replaced(head, map, room)?;
            let args = each(args, |a| replaced(a, map, room))?;
            Expr::normal(head, args)
        }
        ExprKind::Association(a) => {
            enter(room)?;
            let rules = each(a.rules(), |r| replaced(r, map, room))?;
            Expr::association(rules).unwrap_or_else(|_| e.clone())
        }
        ExprKind::Number(_) | ExprKind::String(_) => e.clone(),
    })
}

/// `v` renamed for a scoping construct: `y` becomes `y$` in the same
/// context; a name that already ends in `$` stays. `None` if the new name
/// cannot be made, which leaves `v` as it is.
fn dollar(v: SymbolId) -> Option<SymbolId> {
    let name = v.name();
    if name.short().ends_with('$') {
        return Some(v);
    }
    SymbolId::intern(&format!("{}{}$", name.context(), name.short())).ok()
}

#[cfg(test)]
mod tests;
