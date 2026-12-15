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
        let renamed = renamed(expr, names);
        Template {
            expr: expr.clone(),
            names: names.iter().map(|&n| Expr::symbol(n)).collect(),
            root: node(&renamed, names),
        }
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
        let value = |slot: usize| -> &[Expr] {
            let name = &self.names[slot];
            match bindings.lookup(name.as_symbol().expect("a name is a symbol")) {
                Some(value) => value.unwrap_or_default(),
                None => std::slice::from_ref(name),
            }
        };
        whole(&self.root, &value)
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

/// The template node of `e`, for the names `names`.
fn node(e: &Expr, names: &[SymbolId]) -> Node {
    match e.kind() {
        ExprKind::Symbol(id) => match names.iter().position(|&n| n == id) {
            Some(slot) => Node::Name(slot),
            None => Node::Fixed(e.clone()),
        },
        ExprKind::Normal { head, args } => {
            let head = node(head, names);
            let args: Box<[Node]> = args.iter().map(|a| node(a, names)).collect();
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
            let rules: Box<[Node]> = a.rules().iter().map(|r| node(r, names)).collect();
            if rules.iter().all(|r| matches!(r, Node::Fixed(_))) {
                Node::Fixed(e.clone())
            } else {
                Node::Association(rules)
            }
        }
        ExprKind::Number(_) | ExprKind::String(_) => Node::Fixed(e.clone()),
    }
}

/// `node` with values put in, where it stands alone: the whole template or
/// a head.
fn whole<'v>(node: &Node, value: &impl Fn(usize) -> &'v [Expr]) -> Expr {
    match node {
        Node::Name(slot) => match value(*slot) {
            [one] => one.clone(),
            many => Expr::normal(system::Sequence, many.iter().cloned()),
        },
        _ => {
            let mut out = Vec::with_capacity(1);
            spliced(node, value, &mut out);
            out.pop()
                .unwrap_or_else(|| Expr::normal(system::Sequence, []))
        }
    }
}

/// Pushes `node` with values put in onto `out`, splicing sequences.
fn spliced<'v>(node: &Node, value: &impl Fn(usize) -> &'v [Expr], out: &mut Vec<Expr>) {
    match node {
        Node::Fixed(e) => out.push(e.clone()),
        Node::Name(slot) => out.extend(value(*slot).iter().cloned()),
        Node::Call { head, args } => {
            let head = whole(head, value);
            let mut items = Vec::with_capacity(args.len());
            for a in args {
                spliced(a, value, &mut items);
            }
            out.push(Expr::normal(head, items));
        }
        Node::Association(rules) => {
            let mut items = Vec::with_capacity(rules.len());
            for r in rules {
                spliced(r, value, &mut items);
            }
            // A value that is not a rule leaves the call unevaluated.
            let a = Expr::association(items.iter().cloned())
                .unwrap_or_else(|_| Expr::normal(system::Association, items));
            out.push(a);
        }
    }
}

/// `e` with the local variables of its scoping constructs renamed where
/// their body contains one of `names` (see [`Template`]).
fn renamed(e: &Expr, names: &[SymbolId]) -> Expr {
    if !mentions(e, names) {
        return e.clone();
    }
    let (head, args) = match e.kind() {
        ExprKind::Normal { head, args } => (head, args),
        ExprKind::Association(a) => {
            let rules: Vec<Expr> = a.rules().iter().map(|r| renamed(r, names)).collect();
            return Expr::association(rules).unwrap_or_else(|_| e.clone());
        }
        _ => return e.clone(),
    };
    // Rename this construct's variables first, then look inside, where
    // nested constructs may rename their own.
    if let Some(id) = head.as_symbol()
        && let Some((vars, bodies)) = locals(id, args)
    {
        let vars: Vec<SymbolId> = vars.into_iter().filter(|v| !names.contains(v)).collect();
        if !vars.is_empty() && bodies.iter().any(|b| mentions(b, names)) {
            let map: HashMap<SymbolId, Expr> = vars
                .into_iter()
                .filter_map(|v| Some((v, Expr::symbol(dollar(v)?))))
                .collect();
            let e = replaced(e, &map);
            return children_renamed(&e, names);
        }
    }
    children_renamed(e, names)
}

fn children_renamed(e: &Expr, names: &[SymbolId]) -> Expr {
    let (Some(head), args) = (e.head(), e.args()) else {
        return e.clone();
    };
    Expr::normal(renamed(head, names), args.iter().map(|a| renamed(a, names)))
}

/// The local variables and the bodies of the scoping construct `id[args]`;
/// `None` if it is not one.
fn locals(id: SymbolId, args: &[Expr]) -> Option<(Vec<SymbolId>, Vec<&Expr>)> {
    match (id, args) {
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
            let mut bodies = vec![rhs];
            pattern_parts(lhs, &mut vars, &mut bodies);
            Some((vars, bodies))
        }
        _ => None,
    }
}

/// Collects the pattern names in `lhs` into `vars` and the tests of its
/// conditions into `bodies`.
fn pattern_parts<'e>(lhs: &'e Expr, vars: &mut Vec<SymbolId>, bodies: &mut Vec<&'e Expr>) {
    let ExprKind::Normal { head, args } = lhs.kind() else {
        return;
    };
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
        pattern_parts(p, vars, bodies);
        return;
    }
    pattern_parts(head, vars, bodies);
    for a in args {
        pattern_parts(a, vars, bodies);
    }
}

/// Whether one of `names` appears in `e`, heads included.
fn mentions(e: &Expr, names: &[SymbolId]) -> bool {
    match e.kind() {
        ExprKind::Symbol(id) => names.contains(&id),
        ExprKind::Normal { head, args } => {
            mentions(head, names) || args.iter().any(|a| mentions(a, names))
        }
        ExprKind::Association(a) => a.rules().iter().any(|r| mentions(r, names)),
        ExprKind::Number(_) | ExprKind::String(_) => false,
    }
}

/// `e` with each symbol in `map` replaced, everywhere.
fn replaced(e: &Expr, map: &HashMap<SymbolId, Expr>) -> Expr {
    match e.kind() {
        ExprKind::Symbol(id) => map.get(&id).cloned().unwrap_or_else(|| e.clone()),
        ExprKind::Normal { head, args } => {
            Expr::normal(replaced(head, map), args.iter().map(|a| replaced(a, map)))
        }
        ExprKind::Association(a) => {
            let rules: Vec<Expr> = a.rules().iter().map(|r| replaced(r, map)).collect();
            Expr::association(rules).unwrap_or_else(|_| e.clone())
        }
        ExprKind::Number(_) | ExprKind::String(_) => e.clone(),
    }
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
