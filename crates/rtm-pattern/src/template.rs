// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Putting the values of pattern names into an expression, such as the
//! right side of a rule.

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
///   `With`, `Module` and `Compile`, whose body is their second argument
///   (`With[{x = 1}, {y = x}, body]` is `With[{x = 1}, With[{y = x},
///   body]]`), and the rules and assignments `->`, `:>`, `=`, `:=`, `^=`,
///   `^:=`, `/: =` and `/: :=`, whose local variables are the pattern
///   names of their left side and whose body is their right side with the
///   conditions of the left. A variable is renamed where it is introduced
///   and in the body, where the renaming goes on into the constructs
///   inside whose body has it free (see [`substitute_scoped`]), but not in
///   an initial value (`{y = init}`), the attributes of a function or the
///   rest of the left side of a rule, out of its reach: `f[x_] :>
///   With[{y = y}, x + y]` on `f[1]` gives `With[{y$ = y}, 1 + y$]`.
///   Renaming depends only on the expression and the names, so it is done
///   here, once.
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
        let watched: Vec<Name> = names.iter().map(|&n| (n, None)).collect();
        let renamed = walk(expr, &watched, room)
            .map_err(deep)?
            .unwrap_or_else(|| expr.clone());
        Ok(Template {
            expr: expr.clone(),
            names: names.iter().map(|&n| Expr::symbol(n)).collect(),
            root: node(&renamed, names, room).map_err(deep)?,
        })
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

    /// Calls `f` with each expression the template holds, each handle
    /// once, as [`Pattern::for_each_expr`](crate::Pattern::for_each_expr)
    /// does.
    pub fn for_each_expr(&self, f: &mut dyn FnMut(&Expr)) {
        f(&self.expr);
        for n in &self.names {
            f(n);
        }
        self.root.for_each_expr(f);
    }
}

impl Node {
    /// Calls `f` with each expression the node holds, each handle once.
    fn for_each_expr(&self, f: &mut dyn FnMut(&Expr)) {
        match self {
            Node::Fixed(e) => f(e),
            Node::Name(_) => {}
            Node::Call { head, args } => {
                head.for_each_expr(f);
                args.iter().for_each(|a| a.for_each_expr(f));
            }
            Node::Association(rules) => rules.iter().for_each(|r| r.for_each_expr(f)),
        }
    }
}

/// `expr` with the values of `bindings` put in: a [`Template`] made and
/// used once.
pub fn substitute(expr: &Expr, bindings: &Bindings<'_>) -> Expr {
    let names: Vec<SymbolId> = bindings.iter().map(|(name, _)| name).collect();
    Template::new(expr, &names).instantiate(bindings)
}

/// `expr` with `values[i]` put in for `names[i]`, each value as it is (a
/// `Sequence` too), as Mathematica's `Function` and `With` put in the
/// values of their variables, calling `room` before going one level
/// deeper (see [`Pattern::guarded`](crate::Pattern::guarded)).
///
/// Where a [`Template`] puts in the values of a rule's names everywhere,
/// here a name is put in only where it is free: not inside a scoping
/// construct that has it as a local variable, except in the parts out of
/// the construct's reach, its initial values (`{y = init}`), the
/// attributes of a function and the left side of a rule but for its
/// pattern names and conditions. `Function[x, Function[x, x]][1]` is
/// `Function[x, x]`, `Function[x, With[{x = x}, x]][1]` is
/// `With[{x = 1}, x]`. The other variables of a construct in whose body a
/// name is free are renamed, as in a template: `Function[x, Function[y,
/// x + y]][y]` is `Function[y$, y + y$]`.
///
/// # Errors
///
/// [`TooDeep`](PatternErrorKind::TooDeep), about `expr`, when `room`
/// says no.
///
/// # Panics
///
/// If there are not as many values as names.
pub fn substitute_scoped<R: Fn() -> bool + ?Sized>(
    expr: &Expr,
    names: &[SymbolId],
    values: &[Expr],
    room: &R,
) -> Result<Expr, PatternError> {
    assert_eq!(names.len(), values.len(), "a value for each name");
    // On the stack for the few names functions usually have.
    let mut few = [(system::Null, None); 4];
    let many: Vec<Name>;
    let names: &[Name] = if names.len() <= few.len() {
        for (slot, (&n, v)) in few.iter_mut().zip(names.iter().zip(values)) {
            *slot = (n, Some(v));
        }
        &few[..names.len()]
    } else {
        many = names
            .iter()
            .zip(values)
            .map(|(&n, v)| (n, Some(v)))
            .collect();
        &many
    };
    match walk(expr, names, room) {
        Ok(new) => Ok(new.unwrap_or_else(|| expr.clone())),
        Err(Deep) => Err(PatternError::new(PatternErrorKind::TooDeep, expr)),
    }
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

/// What a part of a scoping construct is to the construct's local
/// variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// A local variable where the construct introduces it: `y` in
    /// `Function[y, …]`, in `{y = 1}` or in `y_`.
    Binding,
    /// Where the local variables are bound: a body, the right side of a
    /// rule and the conditions of its left side.
    Body,
    /// Out of their reach: an initial value (`{y = init}`), the
    /// attributes of a function, and the left side of a rule but for its
    /// pattern names and conditions.
    Outside,
}

/// The kinds of scoping constructs.
#[derive(Debug, Clone, Copy)]
enum Shape {
    /// `Function[params, body, attributes]`.
    Function,
    /// `With`, `Module` or `Compile`: a list of variables (`y`,
    /// `y = init`, `y := init`, Compile's `{y, _Real}`), then the body.
    Spec,
    /// `With[spec1, spec2, …, body]`, which is
    /// `With[spec1, With[spec2, …, body]]`.
    Nested,
    /// A rule or an assignment, with its left side at this index and its
    /// right side next.
    Rule(usize),
}

/// The shape of `head[args]` if it is a scoping construct.
fn shape(head: &Expr, args: &[Expr]) -> Option<Shape> {
    let id = head.as_symbol()?;
    match (id, args) {
        // `Function[Null, body, attributes]` has only slots.
        (system::Function, [params, _, ..]) if !params.is_symbol(system::Null) => {
            Some(Shape::Function)
        }
        (system::With, [spec, _, _, ..]) if spec.has_head(system::List) => Some(Shape::Nested),
        (system::With | system::Module | system::Compile, [spec, _, ..])
            if spec.has_head(system::List) =>
        {
            Some(Shape::Spec)
        }
        (
            system::Rule
            | system::RuleDelayed
            | system::Set
            | system::SetDelayed
            | system::UpSet
            | system::UpSetDelayed,
            [_, _],
        ) => Some(Shape::Rule(0)),
        (system::TagSet | system::TagSetDelayed, [_, _, _]) => Some(Shape::Rule(1)),
        _ => None,
    }
}

/// What to do with a part of a scoping construct: its replacement, or
/// `None` to keep it.
type Visit<'f> = dyn FnMut(Role, &Expr) -> Result<Option<Expr>, Deep> + 'f;

/// Arguments, some of them replaced: they are copied at the first.
struct Changed<'a> {
    old: &'a [Expr],
    new: Option<Vec<Expr>>,
}

impl<'a> Changed<'a> {
    fn new(old: &'a [Expr]) -> Self {
        Changed { old, new: None }
    }

    /// Replaces the `i`-th by `e`, if any.
    fn set(&mut self, i: usize, e: Option<Expr>) {
        if let Some(e) = e {
            let old = self.old;
            self.new.get_or_insert_with(|| old.to_vec())[i] = e;
        }
    }

    /// Replaces each from the `from`-th on by what `f` gives for it.
    fn each(&mut self, role: Role, from: usize, f: &mut Visit<'_>) -> Result<(), Deep> {
        for i in from..self.old.len() {
            let e = f(role, &self.old[i])?;
            self.set(i, e);
        }
        Ok(())
    }

    /// `head[…]` with the replacements; `None` when there are none.
    fn call(self, head: &Expr) -> Option<Expr> {
        self.new.map(|args| Expr::normal(head.clone(), args))
    }
}

/// The arguments of the scoping construct `head[args]` of shape `shape`
/// with each of its parts replaced by what `f` gives for it, called in
/// order; `None` when nothing is.
fn parts_mapped<R: Fn() -> bool + ?Sized>(
    shape: Shape,
    head: &Expr,
    args: &[Expr],
    f: &mut Visit<'_>,
    room: &R,
) -> Result<Option<Vec<Expr>>, Deep> {
    let mut out = Changed::new(args);
    match shape {
        Shape::Function => {
            let params = &args[0];
            let new = if params.as_symbol().is_some() {
                f(Role::Binding, params)?
            } else if params.has_head(system::List) {
                let mut items = Changed::new(params.args());
                for (i, p) in params.args().iter().enumerate() {
                    let role = if p.as_symbol().is_some() {
                        Role::Binding
                    } else {
                        Role::Outside
                    };
                    items.set(i, f(role, p)?);
                }
                items.call(&Expr::symbol(system::List))
            } else {
                f(Role::Outside, params)?
            };
            out.set(0, new);
            out.set(1, f(Role::Body, &args[1])?);
            out.each(Role::Outside, 2, f)?;
        }
        Shape::Spec => {
            out.set(0, spec_mapped(&args[0], f)?);
            out.set(1, f(Role::Body, &args[1])?);
            out.each(Role::Outside, 2, f)?;
        }
        Shape::Nested => {
            out.set(0, spec_mapped(&args[0], f)?);
            let inner = Expr::normal(head.clone(), args[1..].iter().cloned());
            if let Some(new) = f(Role::Body, &inner)? {
                debug_assert_eq!(new.args().len(), args.len() - 1, "the same arguments");
                for (i, a) in new.args().iter().enumerate() {
                    out.set(i + 1, Some(a.clone()));
                }
            }
        }
        Shape::Rule(lhs) => {
            for (i, tag) in args[..lhs].iter().enumerate() {
                out.set(i, f(Role::Outside, tag)?);
            }
            out.set(lhs, lhs_mapped(&args[lhs], f, room)?);
            out.set(lhs + 1, f(Role::Body, &args[lhs + 1])?);
        }
    }
    Ok(out.new)
}

/// The list of variables `spec` of a `With`, `Module` or `Compile`, its
/// parts replaced by `f`'s.
fn spec_mapped(spec: &Expr, f: &mut Visit<'_>) -> Result<Option<Expr>, Deep> {
    let mut items = Changed::new(spec.args());
    for (i, v) in spec.args().iter().enumerate() {
        let new = if v.as_symbol().is_some() {
            f(Role::Binding, v)?
        } else if (v.has_head(system::Set)
            || v.has_head(system::SetDelayed)
            || v.has_head(system::List))
            && v.args().first().and_then(Expr::as_symbol).is_some()
        {
            // `y = init`, `y := init`, `{y, _Real}`.
            let mut parts = Changed::new(v.args());
            parts.set(0, f(Role::Binding, &v.args()[0])?);
            parts.each(Role::Outside, 1, f)?;
            parts.call(v.head().expect("a call"))
        } else {
            f(Role::Outside, v)?
        };
        items.set(i, new);
    }
    Ok(items.call(&Expr::symbol(system::List)))
}

/// The left side `lhs` of a rule, its parts replaced by `f`'s: its
/// pattern names are where the rule's variables are introduced, its
/// conditions are part of the rule's body, and the rest is outside.
fn lhs_mapped<R: Fn() -> bool + ?Sized>(
    lhs: &Expr,
    f: &mut Visit<'_>,
    room: &R,
) -> Result<Option<Expr>, Deep> {
    if !binds(lhs, room)? {
        return f(Role::Outside, lhs);
    }
    let ExprKind::Normal { head, args } = lhs.kind() else {
        unreachable!("only a call binds")
    };
    enter(room)?;
    let mut parts = Changed::new(args);
    if head.is_symbol(system::Pattern)
        && let [name, p] = args
        && name.as_symbol().is_some()
    {
        parts.set(0, f(Role::Binding, name)?);
        parts.set(1, lhs_mapped(p, f, room)?);
        return Ok(parts.call(head));
    }
    if head.is_symbol(system::Condition)
        && let [p, test] = args
    {
        parts.set(0, lhs_mapped(p, f, room)?);
        parts.set(1, f(Role::Body, test)?);
        return Ok(parts.call(head));
    }
    let new_head = lhs_mapped(head, f, room)?;
    for (i, a) in args.iter().enumerate() {
        parts.set(i, lhs_mapped(a, f, room)?);
    }
    if new_head.is_none() && parts.new.is_none() {
        return Ok(None);
    }
    Ok(Some(Expr::normal(
        new_head.unwrap_or_else(|| head.clone()),
        parts.new.unwrap_or_else(|| args.to_vec()),
    )))
}

/// Whether the left side `lhs` of a rule has a pattern name or a
/// condition.
fn binds<R: Fn() -> bool + ?Sized>(lhs: &Expr, room: &R) -> Result<bool, Deep> {
    let ExprKind::Normal { head, args } = lhs.kind() else {
        return Ok(false);
    };
    if head.is_symbol(system::Condition)
        || (head.is_symbol(system::Pattern) && args.first().and_then(Expr::as_symbol).is_some())
    {
        return Ok(true);
    }
    enter(room)?;
    if binds(head, room)? {
        return Ok(true);
    }
    for a in args {
        if binds(a, room)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The local variables of the scoping construct `head[args]`.
fn vars<R: Fn() -> bool + ?Sized>(
    shape: Shape,
    head: &Expr,
    args: &[Expr],
    room: &R,
) -> Result<Vec<SymbolId>, Deep> {
    let mut vars = Vec::new();
    parts_mapped(
        shape,
        head,
        args,
        &mut |role, part| {
            if role == Role::Binding
                && let Some(id) = part.as_symbol()
                && !vars.contains(&id)
            {
                vars.push(id);
            }
            Ok(None)
        },
        room,
    )?;
    Ok(vars)
}

/// A name for [`walk`]: with a value, put in where the name is free; with
/// none, only watched, its value to be put in everywhere later by a
/// [`Template`].
type Name<'v> = (SymbolId, Option<&'v Expr>);

/// `names` inside a scoping construct whose local variables are `vars`:
/// those with a value that a variable hides are left out.
fn inside<'v>(names: &[Name<'v>], vars: &[SymbolId]) -> Vec<Name<'v>> {
    names
        .iter()
        .filter(|(n, value)| value.is_none() || !vars.contains(n))
        .cloned()
        .collect()
}

/// Whether one of `names` appears in `e` where it counts: anywhere for a
/// watched name, even where a construct introduces it, and where it is
/// free for a name with a value.
fn mentions<R: Fn() -> bool + ?Sized>(e: &Expr, names: &[Name], room: &R) -> Result<bool, Deep> {
    if names.is_empty() {
        return Ok(false);
    }
    Ok(match e.kind() {
        ExprKind::Symbol(id) => names.iter().any(|(n, _)| *n == id),
        ExprKind::Normal { head, args } => {
            enter(room)?;
            let Some(shape) = shape(head, args) else {
                return Ok(mentions(head, names, room)? || any_mentions(args, names, room)?);
            };
            let inner = inside(names, &vars(shape, head, args, room)?);
            let mut found = false;
            parts_mapped(
                shape,
                head,
                args,
                &mut |role, part| {
                    if !found {
                        found = match role {
                            Role::Binding => names
                                .iter()
                                .any(|(n, value)| value.is_none() && part.is_symbol(*n)),
                            Role::Body => mentions(part, &inner, room)?,
                            Role::Outside => mentions(part, names, room)?,
                        };
                    }
                    Ok(None)
                },
                room,
            )?;
            found
        }
        ExprKind::Association(a) => {
            enter(room)?;
            any_mentions(a.rules(), names, room)?
        }
        ExprKind::Number(_) | ExprKind::String(_) => false,
    })
}

/// Whether one of `names` appears in one of `es` ([`mentions`]).
fn any_mentions<R: Fn() -> bool + ?Sized>(
    es: &[Expr],
    names: &[Name],
    room: &R,
) -> Result<bool, Deep> {
    for e in es {
        if mentions(e, names, room)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether one of `names` appears in the body of the scoping construct
/// `head[args]` ([`mentions`]).
fn body_mentions<R: Fn() -> bool + ?Sized>(
    shape: Shape,
    head: &Expr,
    args: &[Expr],
    names: &[Name],
    room: &R,
) -> Result<bool, Deep> {
    let mut found = false;
    parts_mapped(
        shape,
        head,
        args,
        &mut |role, part| {
            if role == Role::Body && !found {
                found = mentions(part, names, room)?;
            }
            Ok(None)
        },
        room,
    )?;
    Ok(found)
}

/// `e` with the values of `names` put in where they are free and the
/// local variables of its scoping constructs renamed where one of `names`
/// appears in their body ([`mentions`]); `None` when nothing changes.
///
/// A variable is renamed with a `$` where it is introduced and in the
/// body, the renaming going on inside as a value does; a variable that is
/// a watched name is not, its value going in there too.
fn walk<R: Fn() -> bool + ?Sized>(
    e: &Expr,
    names: &[Name],
    room: &R,
) -> Result<Option<Expr>, Deep> {
    if names.is_empty() {
        return Ok(None);
    }
    Ok(match e.kind() {
        ExprKind::Symbol(id) => names
            .iter()
            .find(|(n, _)| *n == id)
            .and_then(|&(_, value)| value.cloned()),
        ExprKind::Normal { head, args } => {
            enter(room)?;
            let Some(shape) = shape(head, args) else {
                let new_head = walk(head, names, room)?;
                let mut new = Changed::new(args);
                for (i, a) in args.iter().enumerate() {
                    new.set(i, walk(a, names, room)?);
                }
                if new_head.is_none() && new.new.is_none() {
                    return Ok(None);
                }
                return Ok(Some(Expr::normal(
                    new_head.unwrap_or_else(|| head.clone()),
                    new.new.unwrap_or_else(|| args.to_vec()),
                )));
            };
            let vars = vars(shape, head, args, room)?;
            let mut inner = inside(names, &vars);
            let mut renames: Vec<(SymbolId, Expr)> = vars
                .iter()
                .filter(|&&v| !names.iter().any(|(n, value)| *n == v && value.is_none()))
                .filter_map(|&v| Some((v, Expr::symbol(dollar(v).filter(|&d| d != v)?))))
                .collect();
            if !renames.is_empty() && body_mentions(shape, head, args, &inner, room)? {
                inner.extend(renames.iter().map(|(v, d)| (*v, Some(d))));
            } else {
                renames.clear();
            }
            let args = parts_mapped(
                shape,
                head,
                args,
                &mut |role, part| match role {
                    Role::Binding => Ok(renames
                        .iter()
                        .find(|(v, _)| part.is_symbol(*v))
                        .map(|(_, d)| d.clone())),
                    Role::Body => walk(part, &inner, room),
                    Role::Outside => walk(part, names, room),
                },
                room,
            )?;
            args.map(|args| Expr::normal(head.clone(), args))
        }
        ExprKind::Association(a) => {
            enter(room)?;
            let rules = a.rules();
            let mut new = Changed::new(rules);
            for (i, r) in rules.iter().enumerate() {
                new.set(i, walk(r, names, room)?);
            }
            new.new.map(|rules| {
                Expr::association(rules.iter().cloned())
                    .unwrap_or_else(|_| Expr::normal(system::Association, rules))
            })
        }
        ExprKind::Number(_) | ExprKind::String(_) => None,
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
