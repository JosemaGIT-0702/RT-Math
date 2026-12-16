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
//!
//! Next to an inexact number, numeric terms become numbers at its
//! precision when their value is one: `Plus` and `Times` take
//! [`numeric_arguments`] (`2. Pi` is `6.283185307179586`, `x + 1. + Pi` is
//! `4.141592653589793 + x`, but `2. f[1]` stays) and `Power`
//! [`numeric_power`] (`2.^Pi`, `E^1.5`). At more digits than machine
//! numbers have, `Pi` and `E` make it `General::unavail` until Phase 3:
//! ``1.`30 + Pi``.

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

    /// The value of `e` with its numbers and constants at the precision,
    /// evaluated.
    fn value(&self, ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Value> {
        let converted = match self.expr(ev, e) {
            Ok(converted) => converted,
            Err(Halt::Failed(failure)) => return Ok(Value::Failed(failure.into())),
            Err(Halt::Stop(stop)) => return Err(stop),
        };
        let value = ev.evaluate_nested(&converted)?;
        Ok(if value.as_number().is_some() {
            Value::Number(value)
        } else if value.has_head(system::Failure) {
            Value::Failed(Outcome::Value(value))
        } else {
            Value::Other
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

/// `e`, a call of `Plus` or `Times` with an inexact number, with each of
/// its other numeric arguments replaced by its value at the lowest
/// precision of its numbers when that is a number, as in Mathematica:
/// `2. Pi` is `6.283185307179586`, `x + 1. + Pi` is `4.141592653589793 +
/// x`, but `2. f[1]` stays for a numeric function `f` with no value.
/// `None` when no argument changes.
pub(crate) fn numeric_arguments(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Option<Outcome>> {
    let args = e.args();
    let Some(precision) = lowest(args.iter().filter_map(Expr::as_number)) else {
        return Ok(None);
    };
    let numeric = Numeric { precision, call: e };
    let mut values: Option<Vec<Expr>> = None;
    for (i, a) in args.iter().enumerate() {
        if a.as_number().is_some() || !is_numeric(ev, a)? {
            continue;
        }
        let value = match numeric.value(ev, a)? {
            Value::Number(value) => value,
            Value::Failed(failure) => return Ok(Some(failure)),
            Value::Other => continue,
        };
        values.get_or_insert_with(|| args.to_vec())[i] = value;
    }
    let head = e.head().expect("a call");
    Ok(values.map(|values| Outcome::Value(Expr::normal(head.clone(), values))))
}

/// `e`, `b^x` with one of `b` and `x` an inexact number and the other
/// numeric, as a number at that precision: `2.^Pi`, `Pi^0.5`, and `E^1.5`
/// as `e^1.5`.
pub(crate) fn numeric_power(
    ev: &mut Evaluator<'_>,
    e: &Expr,
    b: &Expr,
    x: &Expr,
) -> eval::Result<Option<Outcome>> {
    let (n, other) = match (b.as_number(), x.as_number()) {
        (Some(n), None) => (n, x),
        (None, Some(n)) => (n, b),
        _ => return Ok(None),
    };
    let Some(precision) = n.precision() else {
        return Ok(None);
    };
    if !is_numeric(ev, other)? {
        return Ok(None);
    }
    Ok(match (Numeric { precision, call: e }).value(ev, e)? {
        Value::Number(value) => Some(Outcome::Value(value)),
        Value::Failed(failure) => Some(failure),
        Value::Other => None,
    })
}

/// The value of a numeric expression at a precision.
enum Value {
    Number(Expr),
    /// The failure the conversion or the evaluation gave.
    Failed(Outcome),
    /// Not a number: the expression stays as it is.
    Other,
}

/// How far a machine value must be from a boundary (0, or 1 for a
/// magnitude) to decide on which side the exact value is, and the
/// relative size a sum must keep of its terms for its value to be trusted.
pub(crate) const MARGIN: f64 = 1e-8;

/// The machine value of the numeric `e`, when it can be trusted to about
/// 8 digits: what tells the sign or the argument of an exact numeric
/// expression, as in Mathematica, until Phase 3 decides them with ball
/// arithmetic. `None` when `e` is not numeric, has no machine value, or
/// loses digits: a sum in it is smaller than [`MARGIN`] times its terms
/// (`10^20 Pi - 314159265358979323846`), or `Sin`, `Cos` or `Tan` takes
/// an argument above 2^20.
pub(crate) fn machine_value(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Option<Number>> {
    if !is_numeric(ev, e)? || !trusted(ev, e)? {
        return Ok(None);
    }
    raw_machine_value(ev, e)
}

/// The sign of the real numeric `e`, from its trusted machine value;
/// `None` when it has none, is not real, or is within [`MARGIN`] of 0.
pub(crate) fn machine_sign(
    ev: &mut Evaluator<'_>,
    e: &Expr,
) -> eval::Result<Option<core::cmp::Ordering>> {
    let Some(value) = machine_value(ev, e)? else {
        return Ok(None);
    };
    if value.is_complex() {
        return Ok(None);
    }
    Ok(magnitude(&value).filter(|m| *m >= MARGIN).map(|_| {
        if value.is_negative() {
            core::cmp::Ordering::Less
        } else {
            core::cmp::Ordering::Greater
        }
    }))
}

/// `|n|` for a machine number; `None` beyond the machine range.
pub(crate) fn magnitude(n: &Number) -> Option<f64> {
    let part = |x: Number| x.to_machine().as_real().and_then(|r| r.to_f64());
    let m = part(n.re())?.hypot(part(n.im())?);
    m.is_finite().then_some(m)
}

/// The machine value of the numeric `e`, trusted or not.
fn raw_machine_value(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Option<Number>> {
    let numeric = Numeric {
        precision: Precision::Machine,
        call: e,
    };
    Ok(match numeric.value(ev, e)? {
        Value::Number(value) => value.as_number().cloned(),
        Value::Failed(_) | Value::Other => None,
    })
}

/// Whether the machine value of the numeric `e` keeps about 8 digits (see
/// [`machine_value`]).
fn trusted(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<bool> {
    ev.check_stack()?;
    let ExprKind::Normal { head, args } = e.kind() else {
        return Ok(true);
    };
    for a in args {
        if !trusted(ev, a)? {
            return Ok(false);
        }
    }
    let size = |ev: &mut Evaluator<'_>, x: &Expr| -> eval::Result<Option<f64>> {
        Ok(raw_machine_value(ev, x)?.as_ref().and_then(magnitude))
    };
    match head.as_symbol() {
        Some(system::Plus) => {
            let mut terms = 0.0;
            for a in args {
                let Some(m) = size(ev, a)? else {
                    return Ok(false);
                };
                terms += m;
            }
            let Some(sum) = size(ev, e)? else {
                return Ok(false);
            };
            Ok(sum >= MARGIN * terms)
        }
        Some(system::Sin | system::Cos | system::Tan) => match args {
            [x] => Ok(size(ev, x)?.is_some_and(|m| m <= 1_048_576.0)),
            _ => Ok(true),
        },
        _ => Ok(true),
    }
}

/// The lowest precision of the inexact `numbers`, machine below any big
/// real; `None` when all are exact.
fn lowest<'a>(numbers: impl Iterator<Item = &'a Number>) -> Option<Precision> {
    numbers
        .filter_map(Number::precision)
        .min_by_key(|p| match p {
            Precision::Machine => 0,
            Precision::Bits(bits) => bits.get(),
        })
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
