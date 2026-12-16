// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Exp`, `Log`, `Sin`, `Cos` and `Tan` (RFC 0007, "Numbers and
//! arithmetic", step 8e).
//!
//! As in Mathematica 15:
//!
//! - `Exp[x]` is `E^x`, so `Exp[0]` is 1 and `Exp[1]` is `E`;
//! - `Log[b, z]` is `Log[z]/Log[b]`; with two numbers, one of them a
//!   machine number, it is a machine number: `Log[2., 8]` is `3.`;
//! - machine arguments, real or complex, give machine numbers from
//!   `rtm-num` (the `libm` crate; RFC 0001, "Backend"), which may differ
//!   from Mathematica's in the last digit (`Exp[1.]` is
//!   `2.7182818284590455`), and a result beyond the machine range is a
//!   big real with 53 bits where Mathematica's underflows to `0.`.
//!
//! Undefined values are failures (RFC 0002, deviation 4): `Log[0.]`,
//! `Indeterminate` in Mathematica, gives `Infinity::indet`, and
//! `Log[1., 2.]`, `ComplexInfinity`, gives `Power::infy`. Big-real
//! arguments, such as ``Sin[1.5`30]``, give `General::unavail` until
//! Phase 3 computes them with guaranteed digits. Exact special values
//! (`Log[1]`, `Sin[Pi/6]`) come later in step 8e.

use rtm_core::Attribute::{Listable, NumericFunction, Protected, ReadProtected};
use rtm_core::{Expr, SymbolId, system};
use rtm_num::{NumError, Number};

use super::arithmetic::number_failure;
use super::{Builtin, Outcome, unavailable_call};
use crate::eval::{self, Evaluator};
use crate::failure::{argument_count, argument_range};

#[cfg(test)]
mod tests;

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Exp,
        attributes: &[Listable, NumericFunction, Protected, ReadProtected],
        messages: &[],
        function: Some(exp),
        value: None,
    },
    Builtin {
        symbol: system::Log,
        attributes: FUNCTION,
        messages: &[],
        function: Some(log),
        value: None,
    },
    Builtin {
        symbol: system::Sin,
        attributes: FUNCTION,
        messages: &[],
        function: Some(sin),
        value: None,
    },
    Builtin {
        symbol: system::Cos,
        attributes: FUNCTION,
        messages: &[],
        function: Some(cos),
        value: None,
    },
    Builtin {
        symbol: system::Tan,
        attributes: FUNCTION,
        messages: &[],
        function: Some(tan),
        value: None,
    },
];

/// The attributes of `Log`, `Sin`, `Cos` and `Tan`.
const FUNCTION: &[rtm_core::Attribute] = &[Listable, NumericFunction, Protected];

/// A function of `rtm-num`: `Ok(None)` when it has no number for the
/// argument.
type Function = fn(&Number) -> Result<Option<Number>, NumError>;

/// `Exp[x]`: a number for an inexact number, else `E^x`.
fn exp(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [x] => numeric(e, x, Number::exp).unwrap_or_else(|| {
            Outcome::Value(Expr::normal(
                system::Power,
                [Expr::symbol(system::E), x.clone()],
            ))
        }),
        args => argument_count(system::Exp, args.len(), 1).into(),
    })
}

/// `Log[z]` and `Log[b, z]`.
fn log(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [z] => numeric(e, z, Number::ln).unwrap_or(Outcome::Unevaluated),
        [b, z] => log_base(e, b, z),
        args => argument_range(system::Log, args.len(), 1, 2).into(),
    })
}

/// `Log[b, z]`: `Log[z]/Log[b]`, a machine number when both are numbers
/// and either is a machine number.
fn log_base(e: &Expr, b: &Expr, z: &Expr) -> Outcome {
    if let (Some(base), Some(n)) = (b.as_number(), z.as_number())
        && !(base.is_exact() && n.is_exact())
    {
        if !(base.is_machine() || n.is_machine()) {
            return unavailable_call(e).into();
        }
        return match machine_log(base, n) {
            Ok(Some(value)) => Outcome::Value(Expr::number(value)),
            Ok(None) => unavailable_call(e).into(),
            Err(error) => number_failure(error, e).into(),
        };
    }
    let log = |x: &Expr| Expr::normal(system::Log, [x.clone()]);
    let reciprocal = Expr::normal(system::Power, [log(b), Expr::number(-1)]);
    Outcome::Value(Expr::normal(system::Times, [log(z), reciprocal]))
}

/// `ln z / ln b` at machine precision; `None` when either is beyond the
/// machine range (a big real, which has no logarithm yet).
fn machine_log(b: &Number, z: &Number) -> Result<Option<Number>, NumError> {
    let (Some(lb), Some(lz)) = (b.to_machine().ln()?, z.to_machine().ln()?) else {
        return Ok(None);
    };
    lz.checked_div(&lb).map(Some)
}

/// `Sin[x]`.
fn sin(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(unary(e, system::Sin, Number::sin))
}

/// `Cos[x]`.
fn cos(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(unary(e, system::Cos, Number::cos))
}

/// `Tan[x]`.
fn tan(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(unary(e, system::Tan, Number::tan))
}

/// `f[x]` for a function of one argument with no rules but its numbers.
fn unary(e: &Expr, f: SymbolId, function: Function) -> Outcome {
    match e.args() {
        [x] => numeric(e, x, function).unwrap_or(Outcome::Unevaluated),
        args => argument_count(f, args.len(), 1).into(),
    }
}

/// The value of `e`, `f[x]`, when `x` is an inexact number: a number, the
/// failure of an undefined value, or `General::unavail` for a big real.
/// `None` for other arguments.
fn numeric(e: &Expr, x: &Expr, function: Function) -> Option<Outcome> {
    let n = x.as_number().filter(|n| !n.is_exact())?;
    Some(match function(n) {
        Ok(Some(value)) => Outcome::Value(Expr::number(value)),
        Ok(None) => unavailable_call(e).into(),
        Err(error) => number_failure(error, e).into(),
    })
}
