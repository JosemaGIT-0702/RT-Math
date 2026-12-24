// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Function`: pure functions, with named parameters (`Function[x, x^2]`)
//! or slots (`#^2 &`), and their application (RFC 0007, "Scoping and
//! contexts"), as in Mathematica 15.
//!
//! - **Named parameters** take the first arguments, the others are left
//!   out; too few arguments are `Function::fpct`. Their values go into the
//!   body as they are, even under `Hold`, but not into a scoping construct
//!   (`Function`, `Module`, `With`, a rule or an assignment) that has the
//!   parameter as a local variable; the local variables of a construct
//!   whose body mentions a parameter are renamed with a `$`, so that no
//!   value is captured: `Function[x, Function[y, x + y]][y]` is
//!   `Function[y$, y + y$]` ([`Template::scoped`]).
//! - **Slots** `#n` take the `n`-th argument and `#0` the function itself,
//!   `##n` the arguments from the `n`-th on, spliced (under `Hold` too),
//!   and `#name` the value of the key `"name"` in an association given as
//!   the first argument. They belong to the innermost function without
//!   named parameters: one inside a slot function is left alone, one
//!   inside a function with named parameters is filled. Slots are not
//!   renamed, as in Mathematica: `(Function[x, x + #] &)[x]` is
//!   `Function[x, x + x]`.
//! - **Attributes**, the third argument, apply to the calls of the
//!   function as to those of a symbol: `Function[x, Hold[x], HoldAll]`.
//!
//! A malformed function fails when it is evaluated (`Function[]`,
//! `Function[1, 2]`), so a call of it fails once, where Mathematica gives
//! the message twice, once for the head and once for the call. A slot
//! that cannot be filled is an error (RFC 0002, deviation 15), where
//! Mathematica leaves it in the body.

use rtm_core::Attribute::{HoldAll, Protected};
use rtm_core::{Attribute, Attributes, Expr, ExprKind, SymbolId, system};
use rtm_num::{Integer, Number};
use rtm_pattern::Template;

use super::{Builtin, Outcome, error};
use crate::eval::{self, Evaluator, Stop};
use crate::failure::{Failure, argument_range};

pub(super) const BUILTINS: &[Builtin] = &[Builtin {
    symbol: system::Function,
    attributes: &[HoldAll, Protected],
    messages: &[
        error("fpct", "Too many parameters in `1` to be filled from `2`."),
        error(
            "flpar",
            "Parameter specification `1` in `2` should be a symbol or a list of symbols.",
        ),
        error("fdup", "Duplicate parameter `1` found in `2`."),
        error("slotn", "Slot number `1` in `2` cannot be filled from `3`."),
        error("slota", "Named slot `1` in `2` cannot be filled from `3`."),
        error(
            "slot1",
            "`3` is expected to have an Association as the first argument.",
        ),
        error(
            "slot",
            "`1` (in `2`) should contain a non-negative integer or string.",
        ),
        error("slotp", "`1` (in `2`) should contain a positive integer."),
        error(
            "slots",
            "SlotSequence[`1`] in `2` cannot be filled from `3`.",
        ),
    ],
    function: Some(function),
    value: None,
}];

/// `Function[…]` itself: checked, and left as it is.
fn function(_: &mut Evaluator<'_>, f: &Expr) -> eval::Result<Outcome> {
    let args = f.args();
    if !(1..=3).contains(&args.len()) {
        return Ok(argument_range(system::Function, args.len(), 1, 3).into());
    }
    if let Err(failure) = parameters(f) {
        return Ok(failure.into());
    }
    if let [_, _, attributes] = args {
        for a in list(attributes) {
            if a.as_symbol().and_then(Attribute::from_symbol).is_none() {
                return Ok(Failure::new(system::Attributes, "attnf", [a.clone()]).into());
            }
        }
    }
    Ok(Outcome::Unevaluated)
}

/// The parameters of a function.
enum Parameters {
    /// None: the body has slots (`#^2 &`, `Function[Null, …]`).
    Slots,
    Named(Vec<SymbolId>),
}

/// The parameters of the function `f`, or the failure of a malformed
/// specification.
fn parameters(f: &Expr) -> Result<Parameters, Failure> {
    let [spec, _, ..] = f.args() else {
        return Ok(Parameters::Slots);
    };
    if spec.is_symbol(system::Null) {
        return Ok(Parameters::Slots);
    }
    let flpar = || Failure::new(system::Function, "flpar", [spec.clone(), f.clone()]);
    if let Some(id) = spec.as_symbol() {
        return Ok(Parameters::Named(vec![id]));
    }
    if !spec.has_head(system::List) {
        return Err(flpar());
    }
    let mut names = Vec::with_capacity(spec.args().len());
    for p in spec.args() {
        let id = p.as_symbol().ok_or_else(flpar)?;
        if names.contains(&id) {
            return Err(Failure::new(
                system::Function,
                "fdup",
                [p.clone(), spec.clone()],
            ));
        }
        names.push(id);
    }
    Ok(Parameters::Named(names))
}

/// The attributes the calls of `head` have when it is a function
/// (`Function[x, Hold[x], HoldAll]`): its third argument's, unknown names
/// left out. None for any other head. Out of line: heads that are not
/// symbols are rare.
#[inline(never)]
pub(crate) fn attributes(head: &Expr) -> Attributes {
    let mut attributes = Attributes::EMPTY;
    if head.has_head(system::Function)
        && let [_, _, given] = head.args()
    {
        for a in list(given) {
            if let Some(attribute) = a.as_symbol().and_then(Attribute::from_symbol) {
                attributes.insert(attribute);
            }
        }
    }
    attributes
}

/// `e`, a call whose head is a function, applied: its body with the
/// arguments put in, to be evaluated next, or the failure of arguments that
/// do not fit. `e` is the call as rules see it, without `Unevaluated`.
pub(crate) fn applied(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let f = e.head().expect("a call");
    let (Ok(parameters), [body] | [_, body] | [_, body, _]) = (parameters(f), f.args()) else {
        return Ok(Outcome::Unevaluated);
    };
    let args = e.args();
    let room = ev.room();
    match parameters {
        Parameters::Named(names) => {
            if args.len() < names.len() {
                let spec = Expr::normal(system::List, names.iter().map(|&n| Expr::symbol(n)));
                return Ok(Failure::new(system::Function, "fpct", [spec, e.clone()]).into());
            }
            let template = Template::scoped(body, &names, &room).map_err(|_| Stop::StackLimit)?;
            let value = template
                .instantiate_values(&args[..names.len()], &room)
                .ok_or(Stop::StackLimit)?;
            Ok(Outcome::Value(value))
        }
        Parameters::Slots => {
            let slots = Slots { f, args, call: e };
            match slots.filled(body, &room) {
                Ok(value) => Ok(Outcome::Value(value.unwrap_or_else(|| body.clone()))),
                Err(Unfilled::Failed(failure)) => Ok(failure.into()),
                Err(Unfilled::Deep) => Err(Stop::StackLimit),
            }
        }
    }
}

/// Why slots could not be filled.
enum Unfilled {
    Failed(Failure),
    /// Ran out of room on the stack.
    Deep,
}

/// The values for the slots of a call of a slot function.
struct Slots<'a> {
    f: &'a Expr,
    args: &'a [Expr],
    call: &'a Expr,
}

impl Slots<'_> {
    /// `e` with its slots filled; `None` when it has none.
    fn filled(&self, e: &Expr, room: &impl Fn() -> bool) -> Result<Option<Expr>, Unfilled> {
        let ExprKind::Normal { head, args } = e.kind() else {
            if let Some(a) = e.as_association() {
                if !room() {
                    return Err(Unfilled::Deep);
                }
                let Some(rules) = self.each(a.rules(), room)? else {
                    return Ok(None);
                };
                return Ok(Some(Expr::association(rules).unwrap_or_else(|_| e.clone())));
            }
            return Ok(None);
        };
        if head.is_symbol(system::Slot) {
            return self.slot(e).map(Some);
        }
        if head.is_symbol(system::SlotSequence) {
            let values = self.sequence(e)?;
            return Ok(Some(Expr::normal(system::Sequence, values.iter().cloned())));
        }
        // The slots of a slot function inside are its own.
        if head.is_symbol(system::Function) && matches!(parameters(e), Ok(Parameters::Slots)) {
            return Ok(None);
        }
        if !room() {
            return Err(Unfilled::Deep);
        }
        let new_head = self.filled(head, room)?;
        let new_args = self.each(args, room)?;
        if new_head.is_none() && new_args.is_none() {
            return Ok(None);
        }
        Ok(Some(Expr::normal(
            new_head.unwrap_or_else(|| head.clone()),
            new_args.unwrap_or_else(|| args.to_vec()),
        )))
    }

    /// `es` with their slots filled, a slot sequence among them spliced;
    /// `None` when none has a slot.
    fn each(&self, es: &[Expr], room: &impl Fn() -> bool) -> Result<Option<Vec<Expr>>, Unfilled> {
        let mut out: Option<Vec<Expr>> = None;
        for (i, e) in es.iter().enumerate() {
            if e.has_head(system::SlotSequence) {
                let values = self.sequence(e)?;
                let out = out.get_or_insert_with(|| es[..i].to_vec());
                out.extend(values.iter().cloned());
                continue;
            }
            match self.filled(e, room)? {
                Some(new) => out.get_or_insert_with(|| es[..i].to_vec()).push(new),
                None => {
                    if let Some(out) = &mut out {
                        out.push(e.clone());
                    }
                }
            }
        }
        Ok(out)
    }

    /// The value of the slot `e`, `Slot[…]`.
    fn slot(&self, e: &Expr) -> Result<Expr, Unfilled> {
        let fail = |tag: &'static str, params: Vec<Expr>| {
            Err(Unfilled::Failed(Failure::new(
                system::Function,
                tag,
                params,
            )))
        };
        let [arg] = e.args() else {
            return fail("slot", vec![e.clone(), self.f.clone()]);
        };
        if let Some(name) = arg.as_str() {
            let Some(association) = self.args.first().and_then(Expr::as_association) else {
                return fail("slot1", vec![e.clone(), self.f.clone(), self.call.clone()]);
            };
            return match association.get(arg) {
                Some(rule) => Ok(rule.args()[1].clone()),
                None => fail(
                    "slota",
                    vec![Expr::string(name), self.f.clone(), self.args[0].clone()],
                ),
            };
        }
        match index(arg) {
            Some(0) => Ok(self.f.clone()),
            Some(n) if n <= self.args.len() => Ok(self.args[n - 1].clone()),
            Some(_) => fail(
                "slotn",
                vec![arg.clone(), self.f.clone(), self.call.clone()],
            ),
            None => fail("slot", vec![e.clone(), self.f.clone()]),
        }
    }

    /// The values of the slot sequence `e`, `SlotSequence[…]`.
    fn sequence(&self, e: &Expr) -> Result<&[Expr], Unfilled> {
        let n = match e.args() {
            [arg] => index(arg).filter(|&n| n > 0),
            _ => None,
        };
        let Some(n) = n else {
            let failure = Failure::new(system::Function, "slotp", [e.clone(), self.f.clone()]);
            return Err(Unfilled::Failed(failure));
        };
        if n > self.args.len() + 1 {
            let params = [e.args()[0].clone(), self.f.clone(), self.call.clone()];
            return Err(Unfilled::Failed(Failure::new(
                system::Function,
                "slots",
                params,
            )));
        }
        Ok(&self.args[n - 1..])
    }
}

/// `e` as the index of a slot: a non-negative machine integer.
fn index(e: &Expr) -> Option<usize> {
    let n: &Number = e.as_number()?;
    let n: &Integer = n.as_integer()?;
    n.to_i64().and_then(|n| usize::try_from(n).ok())
}

/// The elements of `e` if it is a list, else `e` itself.
fn list(e: &Expr) -> &[Expr] {
    if e.has_head(system::List) {
        e.args()
    } else {
        core::slice::from_ref(e)
    }
}

#[cfg(test)]
mod tests;
