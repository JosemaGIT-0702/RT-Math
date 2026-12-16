// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `N`, `NumericQ` and the constants `Pi` and `E` (RFC 0007, "Numbers and
//! arithmetic", step 8e).
//!
//! As in Mathematica 15, `N[e]` turns every number and constant in `e`
//! into a machine number and evaluates the result: `N[Sin[1]]` is
//! `0.8414709848078965`, `N[f[1/2]]` is `f[0.5]`. It goes into held
//! expressions without evaluating them (`N[Hold[Pi + 1]]` is
//! `Hold[3.141592653589793 + 1.]`), into the values of associations but not
//! their keys, and into heads. An exact exponent stays exact unless its base
//! is a number: `N[x^2]` is `x^2`, `N[Hold[2^3]]` is `Hold[8.]`. Failures
//! are left as they are.
//!
//! `N[e, n]` gives `n` digits: exact numbers are rounded to them, inexact
//! ones lowered to them but never raised (`N[1.5, 30]` is `1.5`).
//! `N[e, MachinePrecision]` is `N[e]`. Until Phase 3 computes constants and
//! elementary functions with guaranteed digits, `Pi` and `E` at `n` digits
//! give `General::unavail`, as do `Sin`, `Exp` and the others of big reals.
//!
//! `NumericQ[e]` is `True` for numbers, `Pi` and `E`, and calls of
//! `NumericFunction` heads whose arguments all are numeric.

use core::f64::consts;

use rtm_core::Attribute::{Constant, NumericFunction, Protected, ReadProtected};
use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_num::{Integer, Number, Precision, Real};

use super::{Builtin, MessageText, Outcome, error, unavailable_call};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count, argument_range};

#[cfg(test)]
mod tests;

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::N,
        attributes: &[Protected],
        messages: N_MESSAGES,
        function: Some(n),
        value: None,
    },
    Builtin {
        symbol: system::NumericQ,
        attributes: &[Protected],
        messages: &[],
        function: Some(numeric_q),
        value: None,
    },
    Builtin {
        symbol: system::Pi,
        attributes: CONSTANT,
        messages: &[],
        function: None,
        value: None,
    },
    Builtin {
        symbol: system::E,
        attributes: CONSTANT,
        messages: &[],
        function: None,
        value: None,
    },
    Builtin {
        symbol: system::MachinePrecision,
        attributes: &[Constant, Protected],
        messages: &[],
        function: None,
        value: None,
    },
];

/// The attributes of the mathematical constants.
const CONSTANT: &[rtm_core::Attribute] = &[Constant, Protected, ReadProtected];

/// `N`'s messages.
const N_MESSAGES: &[MessageText] = &[
    error(
        "precbd",
        "Requested precision `1` is not a machine-sized real number between \
         $MinPrecision and $MaxPrecision.",
    ),
    error(
        "arg",
        "Argument `1` is not of the form {precision, accuracy}.",
    ),
];

/// `N[e]` and `N[e, n]`.
fn n(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let (x, precision) = match e.args() {
        [x] => (x, Precision::Machine),
        [x, p] => match precision(ev, e, p) {
            Ok(precision) => (x, precision),
            Err(failure) => return Ok(failure.into()),
        },
        args => return Ok(argument_range(system::N, args.len(), 1, 2).into()),
    };
    let numeric = Numeric { precision, call: e };
    Ok(match numeric.expr(ev, x) {
        Ok(value) => Outcome::Value(value),
        Err(Halt::Failed(failure)) => failure.into(),
        Err(Halt::Stop(stop)) => return Err(stop),
    })
}

/// The precision `p` of `e`, `N[x, p]`, asks for.
fn precision(ev: &Evaluator<'_>, e: &Expr, p: &Expr) -> Result<Precision, Failure> {
    if p.as_symbol() == Some(system::MachinePrecision) {
        return Ok(Precision::Machine);
    }
    if let [_, _] = p.args()
        && p.has_head(system::List)
    {
        // N[x, {precision, accuracy}].
        return Err(unavailable_call(e));
    }
    if p.has_head(system::List) {
        return Err(Failure::new(system::N, "arg", [p.clone()]));
    }
    let digits = p
        .as_number()
        .filter(|n| !n.is_complex())
        .and_then(|n| n.to_machine().as_real()?.to_f64());
    let Some(precision) = digits.and_then(Precision::from_digits) else {
        return Err(Failure::new(system::N, "precbd", [p.clone()]));
    };
    let bytes = u64::from(precision.bits()) / 8;
    let limit = ev.session.settings.max_result_size;
    if bytes > limit {
        let limit = Expr::number(Integer::from(limit));
        return Err(Failure::new(system::General, "maxsize", [e.clone(), limit]));
    }
    Ok(precision)
}

/// Why `N` stopped: the evaluator stopped, or a value is not available.
enum Halt {
    Stop(eval::Stop),
    Failed(Failure),
}

impl From<eval::Stop> for Halt {
    fn from(stop: eval::Stop) -> Halt {
        Halt::Stop(stop)
    }
}

/// `N` at a precision.
struct Numeric<'a> {
    precision: Precision,
    /// The `N` call, for messages.
    call: &'a Expr,
}

impl Numeric<'_> {
    /// `e` with its numbers and constants at the precision.
    fn expr(&self, ev: &mut Evaluator<'_>, e: &Expr) -> Result<Expr, Halt> {
        ev.check_stack()?;
        ev.check_abort()?;
        Ok(match e.kind() {
            ExprKind::Number(x) => Expr::number(x.approximate(self.precision)),
            ExprKind::Symbol(s) => match self.constant(s)? {
                Some(value) => Expr::number(value),
                None => e.clone(),
            },
            ExprKind::String(_) => e.clone(),
            ExprKind::Association(association) => {
                let rules = association
                    .rules()
                    .iter()
                    .map(|rule| match rule.kind() {
                        ExprKind::Normal {
                            head,
                            args: [key, value],
                        } => Ok(Expr::normal(
                            head.clone(),
                            [key.clone(), self.expr(ev, value)?],
                        )),
                        _ => Ok(rule.clone()),
                    })
                    .collect::<Result<Vec<_>, Halt>>()?;
                Expr::association(rules).expect("rules")
            }
            ExprKind::Normal { head, .. }
                if matches!(head.as_symbol(), Some(system::Failure | system::Warning)) =>
            {
                e.clone()
            }
            ExprKind::Normal { head, args } => {
                if let [base, k] = args
                    && head.as_symbol() == Some(system::Power)
                {
                    if base.as_symbol() == Some(system::E) {
                        return self.exp(ev, k);
                    }
                    if k.as_number().is_some_and(Number::is_exact) {
                        return self.power(ev, base, k);
                    }
                }
                let head = self.expr(ev, head)?;
                let args = args
                    .iter()
                    .map(|a| self.expr(ev, a))
                    .collect::<Result<Vec<_>, Halt>>()?;
                Expr::normal(head, args)
            }
        })
    }

    /// `b^k` for an exact `k`, which stays exact: computed when the base
    /// becomes a number, even in a held expression.
    fn power(&self, ev: &mut Evaluator<'_>, b: &Expr, k: &Expr) -> Result<Expr, Halt> {
        let base = self.expr(ev, b)?;
        if let (Some(x), Some(n)) = (base.as_number(), k.as_number())
            && let Ok(Some(value)) = x.pow(n)
        {
            return Ok(Expr::number(value));
        }
        // Undefined powers, such as 0.^(-1), fail when evaluated.
        Ok(Expr::normal(system::Power, [base, k.clone()]))
    }

    /// `E^k`: `e^k` when `k` becomes a number, which is closer than a
    /// power of `e` (`N[E^2]` is `7.38905609893065`, as in Mathematica).
    fn exp(&self, ev: &mut Evaluator<'_>, k: &Expr) -> Result<Expr, Halt> {
        let exponent = self.expr(ev, k)?;
        if let Some(x) = exponent.as_number() {
            match x.exp() {
                Ok(Some(value)) => return Ok(Expr::number(value)),
                // A big real: e at its precision is not available yet.
                Ok(None) => return Err(Halt::Failed(unavailable_call(self.call))),
                // Out of range: the power fails when evaluated.
                Err(_) => {}
            }
        }
        let e = Expr::number(self.constant(system::E)?.expect("a constant"));
        Ok(Expr::normal(system::Power, [e, exponent]))
    }

    /// The value of the constant `s`, if it is one.
    fn constant(&self, s: SymbolId) -> Result<Option<Number>, Halt> {
        let value = match s {
            system::Pi => consts::PI,
            system::E => consts::E,
            _ => return Ok(None),
        };
        if self.precision != Precision::Machine {
            return Err(Halt::Failed(unavailable_call(self.call)));
        }
        Ok(Some(Number::from(Real::from_f64(value).expect("finite"))))
    }
}

/// `NumericQ[e]`.
fn numeric_q(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [x] => Outcome::Value(Expr::symbol(if is_numeric(ev, x)? {
            system::True
        } else {
            system::False
        })),
        args => argument_count(system::NumericQ, args.len(), 1).into(),
    })
}

/// Is `e` numeric: a number, a numeric constant, or a call of a
/// `NumericFunction` head with numeric arguments?
pub(crate) fn is_numeric(ev: &Evaluator<'_>, e: &Expr) -> eval::Result<bool> {
    ev.check_stack()?;
    Ok(match e.kind() {
        ExprKind::Number(_) => true,
        ExprKind::Symbol(s) => matches!(s, system::Pi | system::E),
        ExprKind::Normal { head, args } => {
            let numeric_head = head
                .as_symbol()
                .is_some_and(|h| ev.session.symbols.attributes(h).contains(NumericFunction));
            if !numeric_head {
                return Ok(false);
            }
            for a in args {
                if !is_numeric(ev, a)? {
                    return Ok(false);
                }
            }
            true
        }
        ExprKind::String(_) | ExprKind::Association(_) => false,
    })
}
