// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The evaluation sequence (RFC 0007, "The evaluation sequence").
//!
//! An expression is evaluated as in Mathematica:
//!
//! 1. A number, string or association is itself; a symbol is a built-in
//!    variable's value, the result of its own value, or itself.
//! 2. A normal expression stamped under the session's current stamp is
//!    already evaluated.
//! 3. The head is evaluated, then the arguments its attributes do not
//!    hold. `Evaluate[...]` in a held argument is evaluated, unless the head
//!    is `HoldAllComplete`; `Unevaluated[x]` evaluates to itself.
//! 4. `Sequence[...]` arguments are spliced in, held ones too, unless the
//!    head is `SequenceHold` or `HoldAllComplete`.
//! 5. Attributes reshape the call: `Flat`, `Listable`, `Orderless`
//!    ([`attributes`]).
//! 6. A `Failure` argument of a `NumericFunction` is its value.
//! 7. Rules apply: the up-values of the arguments' tags, then the head's
//!    down-values and built-in function, or for a call head the
//!    sub-values of its innermost symbol. They see each
//!    `Unevaluated[x]` argument as `x`, except under
//!    `HoldAllComplete`; when none applies, the wrappers stay.
//! 8. If a rule applied, its result is evaluated again from step 1;
//!    otherwise the expression is stamped and returned.
//!
//! The limits are in [`limits`].
//!
//! A built-in that reports an error, a call that cannot be threaded and a
//! limit reached all go through [`Evaluator::fail`]: the failure is
//! completed with where it happened and issued as a message, and its
//! `Failure` becomes the value.

mod host;
mod limits;

use rtm_core::{Attribute, Attributes, Expr, ExprKind, system};
use rtm_lang::{Span, Spans};

use crate::attributes::{self, Reshaped};
use crate::builtins::{
    Kind, Outcome, REGISTRY, apply_function, function_attributes, numeric_kernel, unavailable,
};
use crate::definitions::{self, Place};
use crate::failure::{Failure, Severity, location};
use crate::session::{Session, Settings};

use limits::StackGuard;
pub(crate) use limits::{MESSAGES, Stop};

/// The result of evaluating: an expression, or why the whole evaluation
/// stops.
pub(crate) type Result<T = Expr> = core::result::Result<T, Stop>;

/// The text a statement was read from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Source<'a> {
    pub(crate) text: &'a str,
    /// Where its nodes were written.
    pub(crate) spans: &'a Spans,
    /// Where the statement is.
    pub(crate) statement: Span,
}

/// The evaluation of one top-level statement in a session.
pub(crate) struct Evaluator<'s> {
    pub(crate) session: &'s mut Session,
    /// The text of the statement, if it was read from one.
    source: Option<Source<'s>>,
    /// The addresses of the normal expressions being evaluated, outermost
    /// first ([`Expr::as_ptr`]). A failure is located at the innermost of
    /// them written in the source. Addresses rather than clones: a clone
    /// would cost two atomic operations per evaluation.
    path: Vec<*const ()>,
    /// The innermost expression being evaluated when a limit was reached.
    stopped_at: Option<Expr>,
    /// The settings when a limit was reached: a `Block` may have set them
    /// back by the time the failure is made.
    stopped_with: Option<Settings>,
    /// How deeply evaluations nest, as `$RecursionLimit` counts them.
    recursion: usize,
    /// The steps of the match in progress, for `$MatchStepLimit`.
    match_steps: u64,
    stack: StackGuard,
}

impl<'s> Evaluator<'s> {
    /// The value of the statement `e`, read from `source` if given.
    /// Reaching a limit gives a `Failure` and an abort `$Aborted`, for the
    /// whole statement.
    pub(crate) fn top(session: &'s mut Session, e: &Expr, source: Option<Source<'s>>) -> Expr {
        let mut ev = Evaluator {
            session,
            source,
            path: Vec::new(),
            stopped_at: None,
            stopped_with: None,
            recursion: 0,
            match_steps: 0,
            stack: StackGuard::here(),
        };
        match ev.evaluate(e) {
            Ok(value) => value,
            Err(stop) => match stop.failure(&ev.stopped_with.unwrap_or(ev.session.settings)) {
                None => Expr::symbol(system::DollarAborted),
                Some(failure) => {
                    let at = ev.stopped_at.take().unwrap_or_else(|| e.clone());
                    ev.fail(failure, &at)
                }
            },
        }
    }

    /// The value of a call `e` that failed: `failure`, about `e` unless it
    /// names its own expression, located, and issued as an error message.
    pub(crate) fn fail(&mut self, mut failure: Failure, e: &Expr) -> Expr {
        if failure.expression.is_none() {
            failure.expression = Some(e.clone());
        }
        if failure.location.is_none() {
            failure.location = self.location();
        }
        self.session.message(&failure, Severity::Error, None);
        failure.expr()
    }

    /// Issues `failure`, about `e`, as a warning: a built-in that warns
    /// still gives its value, as in Mathematica.
    pub(crate) fn warn(&mut self, mut failure: Failure, e: &Expr) {
        if failure.expression.is_none() {
            failure.expression = Some(e.clone());
        }
        if failure.location.is_none() {
            failure.location = self.location();
        }
        self.session.message(&failure, Severity::Warning, None);
    }

    /// Stops if the kernel thread's stack is nearly used up. Built-ins that
    /// recurse through an expression call it at each level.
    pub(crate) fn check_stack(&self) -> Result<()> {
        self.stack.check()
    }

    /// A check of the stack that does not borrow the evaluator, for
    /// walks through an expression that evaluate as they go.
    pub(crate) fn stack_guard(&self) -> impl Fn() -> Result<()> + use<> {
        let stack = self.stack;
        move || stack.check()
    }

    /// The check of the stack as rtm-pattern takes it
    /// ([`Pattern::guarded`](rtm_pattern::Pattern::guarded)): whether there
    /// is room to go one level deeper.
    pub(crate) fn room(&self) -> impl Fn() -> bool + use<> {
        let stack = self.stack;
        move || stack.check().is_ok()
    }

    /// Where the evaluation is in the source: the innermost expression
    /// being evaluated that was written there, else the statement.
    pub(crate) fn location(&self) -> Option<Expr> {
        let source = self.source?;
        let span = self
            .path
            .iter()
            .rev()
            .find_map(|&address| source.spans.at(address))
            .unwrap_or(source.statement);
        Some(location(source.text, span))
    }

    /// Evaluates `e` where an evaluation in progress needs its value, as a
    /// built-in does for its held arguments (`CompoundExpression`, `If`):
    /// one level deeper for `$RecursionLimit`.
    pub(crate) fn evaluate_nested(&mut self, e: &Expr) -> Result {
        self.deeper()?;
        let value = self.evaluate(e);
        self.recursion -= 1;
        value
    }

    /// Stops if an abort was asked for. Built-ins that loop call it at each
    /// turn.
    pub(crate) fn check_abort(&self) -> Result<()> {
        if self.session.abort.is_set() {
            Err(Stop::Aborted)
        } else {
            Ok(())
        }
    }

    /// Evaluates `e`.
    pub(crate) fn evaluate(&mut self, e: &Expr) -> Result {
        self.stack.check()?;
        self.check_abort()?;
        if e.is_atom() {
            // A number has no rules: it is its own value.
            if e.as_number().is_some() {
                return Ok(e.clone());
            }
            return self.rewrite(e);
        }
        if e.is_evaluated(self.session.stamp) {
            return Ok(e.clone());
        }
        self.path.push(e.as_ptr());
        match self.rewrite(e) {
            Ok(value) => {
                self.path.pop();
                Ok(value)
            }
            // On a stop, the path stays as it is: the statement's failure
            // is located where the evaluation stopped.
            Err(stop) => {
                self.stopped_at.get_or_insert_with(|| e.clone());
                Err(stop)
            }
        }
    }

    /// Evaluates `e` until no rule applies.
    fn rewrite(&mut self, e: &Expr) -> Result {
        let stamp = self.session.stamp;
        let mut current = e.clone();
        let mut iterations = 0;
        loop {
            let (expr, applied) = self.step(&current, iterations > 0)?;
            let Some(next) = applied else {
                expr.mark_evaluated(stamp);
                return Ok(expr);
            };
            // As in Mathematica, the first evaluation counts too:
            // `h[n_] := h[n - 1]` with `$IterationLimit` 20 stops at the
            // 20th rule applied.
            iterations += 1;
            if iterations >= self.session.settings.iteration_limit {
                self.stopped_with = Some(self.session.settings);
                return Err(Stop::IterationLimit);
            }
            if next.is_evaluated(stamp) {
                return Ok(next);
            }
            self.check_abort()?;
            current = next;
        }
    }

    /// One round of the sequence on `e`: `e` with its parts evaluated, and
    /// the result of the rule that applied, if one did. `rewritten` when
    /// `e` is the result of a rule: then the evaluations of its parts are
    /// nested ones for `$RecursionLimit`, as in Mathematica, where plain
    /// descent into an expression as written costs nothing.
    fn step(&mut self, e: &Expr, rewritten: bool) -> Result<(Expr, Option<Expr>)> {
        let ExprKind::Normal { head, args } = e.kind() else {
            return Ok((e.clone(), self.own_value(e)?));
        };
        if rewritten {
            self.deeper()?;
        }
        let parts = self.parts(e, head, args);
        if rewritten {
            self.recursion -= 1;
        }
        let (e, attributes) = parts?;
        if attributes.contains(Attribute::Listable)
            && let Some(value) = self.elementwise(&e)
        {
            return Ok((value.clone(), Some(value)));
        }
        let value = match attributes::reshape(e, attributes) {
            Reshaped::Call(e) => {
                let applied = self.apply(&e, attributes)?;
                return Ok((e, applied));
            }
            Reshaped::Value(value) => value,
            Reshaped::Failed(failure, e) => self.fail(failure, &e),
        };
        Ok((value.clone(), Some(value)))
    }

    /// `e`, `f[{x1, x2, …}]` for a built-in `f` with a numeric kernel (see
    /// [`numeric_kernel`]) and inexact numbers `xi`, computed at once
    /// as `{f[x1], f[x2], …}`, without making and evaluating each call:
    /// the analogue of Mathematica's packed arrays. `None` when `f` has
    /// definitions of its own, which apply to each call, or when an
    /// element has no plain value (a failure, a big real): the general way
    /// then gives it.
    fn elementwise(&self, e: &Expr) -> Option<Expr> {
        let [list] = e.args() else {
            return None;
        };
        if !list.has_head(system::List) {
            return None;
        }
        let f = e.head()?.as_symbol()?;
        let kernel = numeric_kernel(f)?;
        if self.session.symbols.has_rules(f, Place::Down) {
            return None;
        }
        let mut values = Vec::with_capacity(list.args().len());
        for x in list.args() {
            let n = x.as_number().filter(|n| !n.is_exact())?;
            values.push(Expr::number(kernel(n).ok()??));
        }
        let value = Expr::normal(system::List, values);
        // A list of numbers evaluates to itself, unless `List` has
        // definitions: it need not be gone through again.
        if !self.session.symbols.has_rules(system::List, Place::Down) {
            value.mark_evaluated(self.session.stamp);
        }
        Some(value)
    }

    /// `e`, which is `head[args]`, with its head and the arguments it does
    /// not hold evaluated and its sequences spliced; and the attributes of
    /// its new head.
    fn parts(&mut self, e: &Expr, head: &Expr, args: &[Expr]) -> Result<(Expr, Attributes)> {
        let new_head = self.evaluate(head)?;
        let attributes = match new_head.as_symbol() {
            Some(id) => self.session.symbols.attributes(id),
            None => function_attributes(&new_head),
        };
        let complete = attributes.contains(Attribute::HoldAllComplete);
        let splice = !complete && !attributes.contains(Attribute::SequenceHold);
        // The new arguments, made only once one changes.
        let mut new: Option<Vec<Expr>> = None;
        for (i, arg) in args.iter().enumerate() {
            let held = complete
                || attributes.contains(Attribute::HoldAll)
                || (i == 0 && attributes.contains(Attribute::HoldFirst))
                || (i > 0 && attributes.contains(Attribute::HoldRest));
            // The argument's values: one, or several for `Evaluate` of a
            // held sequence; `None` when it stays as it is.
            let mut one = None;
            let mut several = None;
            if !held {
                let value = self.evaluate(arg)?;
                if !Expr::ptr_eq(&value, arg) {
                    one = Some(value);
                }
            } else if !complete && arg.has_head(system::Evaluate) {
                let mut values = Vec::with_capacity(arg.args().len());
                for a in arg.args() {
                    values.push(self.evaluate(a)?);
                }
                several = Some(values);
            }
            let changed: Option<&[Expr]> = match (&one, &several) {
                (Some(value), _) => Some(core::slice::from_ref(value)),
                (_, Some(values)) => Some(values),
                _ => None,
            };
            let spliced = splice && arg_is_sequence(changed, arg);
            if changed.is_none() && !spliced && new.is_none() {
                continue;
            }
            let new = new.get_or_insert_with(|| {
                let mut new = Vec::with_capacity(args.len());
                new.extend_from_slice(&args[..i]);
                new
            });
            let mut push = |value: Expr| {
                if splice && value.has_head(system::Sequence) {
                    new.extend(value.args().iter().cloned());
                } else {
                    new.push(value);
                }
            };
            match (one, several) {
                (Some(value), _) => push(value),
                (_, Some(values)) => values.into_iter().for_each(push),
                _ => push(arg.clone()),
            }
        }
        let e = match new {
            None if Expr::ptr_eq(&new_head, head) => e.clone(),
            None => Expr::normal(new_head, args.iter().cloned()),
            Some(args) => Expr::normal(new_head, args),
        };
        Ok((e, attributes))
    }

    /// The value of the atom `e`: a built-in variable's, or the result of
    /// the own value that applies, if any.
    fn own_value(&mut self, e: &Expr) -> Result<Option<Expr>> {
        let Some(id) = e.as_symbol() else {
            return Ok(None);
        };
        if let Some(value) = REGISTRY.value(id) {
            return Ok(Some(value(self)));
        }
        match self.session.symbols.rules(id, Place::Own) {
            Some(rules) => self.apply_rules(&rules, e),
            None => Ok(None),
        }
    }

    /// The result of the rule for `e` that applies, if any, in
    /// Mathematica's order: the up-values of the arguments' tags, from the
    /// first argument (none under `HoldAllComplete`); then for a symbol
    /// head its down-values and its built-in function, for a call head the
    /// sub-values of its innermost symbol. They see the arguments without
    /// `Unevaluated` (unless the head has `HoldAllComplete`).
    fn apply(&mut self, e: &Expr, attributes: Attributes) -> Result<Option<Expr>> {
        let complete = attributes.contains(Attribute::HoldAllComplete);
        let up = !complete && self.session.symbols.has_up_values();
        // Most calls have no rule to try: they are left at once.
        if !up {
            let symbols = &self.session.symbols;
            let none = match e.head().map(|h| (h, h.as_symbol())) {
                Some((_, Some(f))) => {
                    !symbols.has_rules(f, Place::Down)
                        && matches!(REGISTRY.kind(f), Kind::Plain | Kind::Inert)
                }
                Some((head, None)) => {
                    !head.has_head(system::Function)
                        && definitions::innermost(head)
                            .as_symbol()
                            .is_none_or(|f| !symbols.has_rules(f, Place::Sub))
                }
                None => true,
            };
            if none {
                return Ok(None);
            }
        }
        let bare = if complete { None } else { stripped(e) };
        let call = bare.as_ref().unwrap_or(e);
        if up {
            let mut last = None;
            for arg in call.args() {
                let tag = definitions::tag(arg);
                if tag == last {
                    continue;
                }
                last = tag;
                if let Some(tag) = tag
                    && let Some(rules) = self.session.symbols.rules(tag, Place::Up)
                    && let Some(value) = self.apply_rules(&rules, call)?
                {
                    return Ok(Some(value));
                }
            }
        }
        let Some(head) = e.head() else {
            return Ok(None);
        };
        let Some(f) = head.as_symbol() else {
            if head.has_head(system::Function) {
                return self.apply_function(call, e);
            }
            let sub = definitions::innermost(head)
                .as_symbol()
                .and_then(|f| self.session.symbols.rules(f, Place::Sub));
            return match sub {
                Some(rules) => self.apply_rules(&rules, call),
                None => Ok(None),
            };
        };
        if let Some(rules) = self.session.symbols.rules(f, Place::Down) {
            // A rule can match part of the call of a `Flat` head.
            let value = if attributes.contains(Attribute::Flat) {
                self.apply_flat_rules(&rules, call)?
            } else {
                self.apply_rules(&rules, call)?
            };
            if value.is_some() {
                return Ok(value);
            }
        }
        let function = match REGISTRY.kind(f) {
            Kind::Plain | Kind::Inert => return Ok(None),
            Kind::Unavailable => return Ok(Some(self.fail(unavailable(f), e))),
            Kind::Function(function) => function,
        };
        let outcome = function(self, call)?;
        Ok(match outcome {
            Outcome::Unevaluated => None,
            Outcome::Value(value) => Some(value),
            Outcome::Failed(failure) => Some(self.fail(failure, e)),
        })
    }

    /// The value of `call`, `e` as rules see it, whose head is a function.
    /// Out of line, so that the common calls keep their code as it was laid
    /// out.
    #[inline(never)]
    fn apply_function(&mut self, call: &Expr, e: &Expr) -> Result<Option<Expr>> {
        Ok(match apply_function(self, call)? {
            Outcome::Unevaluated => None,
            Outcome::Value(value) => Some(value),
            Outcome::Failed(failure) => Some(self.fail(failure, e)),
        })
    }

    /// `e` as the left side of an assignment: its head and the arguments
    /// the head does not hold evaluated, sequences spliced, and sorted if
    /// the head is `Orderless`; no rule applied. As in Mathematica, `Flat`
    /// and `Listable` do not reshape it.
    pub(crate) fn lhs(&mut self, e: &Expr) -> Result {
        let ExprKind::Normal { head, args } = e.kind() else {
            return Ok(e.clone());
        };
        let (e, attributes) = self.parts(e, head, args)?;
        Ok(if attributes.contains(Attribute::Orderless) {
            attributes::sorted(e)
        } else {
            e
        })
    }

    /// One level deeper for `$RecursionLimit`.
    fn deeper(&mut self) -> Result<()> {
        self.recursion += 1;
        if self.recursion > self.session.settings.recursion_limit {
            self.stopped_with = Some(self.session.settings);
            return Err(Stop::RecursionLimit);
        }
        Ok(())
    }
}

/// Whether the argument `arg`, evaluated to `changed` if it changed, is a
/// `Sequence` to splice.
fn arg_is_sequence(changed: Option<&[Expr]>, arg: &Expr) -> bool {
    match changed {
        Some(values) => values.iter().any(|v| v.has_head(system::Sequence)),
        None => arg.has_head(system::Sequence),
    }
}

/// `e` with one `Unevaluated` taken off each argument, as rules see it;
/// `None` if no argument has one.
fn stripped(e: &Expr) -> Option<Expr> {
    let args = e.args();
    if !args.iter().any(is_unevaluated) {
        return None;
    }
    let bare = args.iter().map(|a| {
        if is_unevaluated(a) {
            a.args()[0].clone()
        } else {
            a.clone()
        }
    });
    Some(Expr::normal(e.head()?.clone(), bare))
}

/// Whether `e` is `Unevaluated[x]`.
fn is_unevaluated(e: &Expr) -> bool {
    e.has_head(system::Unevaluated) && e.args().len() == 1
}

#[cfg(test)]
pub(crate) mod tests;
