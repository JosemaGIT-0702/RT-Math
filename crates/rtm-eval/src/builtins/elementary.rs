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
//! Phase 3 computes them with guaranteed digits. Exact values of `Log` are
//! in `log.rs`, those of `Sin`, `Cos` and `Tan` in `trig.rs`.

use rtm_core::Attribute::{Listable, NumericFunction, Protected, ReadProtected};
use rtm_core::{Expr, SymbolId, system};
use rtm_num::{NumError, Number};

use super::arithmetic::{indeterminate_failure, number_failure};
use super::{Builtin, Outcome, unavailable_call};
use crate::eval::{self, Evaluator};
use crate::failure::Failure;
use crate::failure::{argument_count, argument_range};

mod log;
#[cfg(test)]
mod tests;
mod trig;

use trig::Trig;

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

/// The function of `rtm-num` that gives `f[x]` for an inexact number `x`,
/// when `f` is one of these built-ins: for computing `f` over a list of
/// numbers at once (see [`Evaluator::elementwise`](crate::eval::Evaluator)).
pub(crate) fn kernel(f: SymbolId) -> Option<Function> {
    [
        (system::Exp, Number::exp as Function),
        (system::Log, Number::ln),
        (system::Sin, Number::sin),
        (system::Cos, Number::cos),
        (system::Tan, Number::tan),
    ]
    .into_iter()
    .find_map(|(g, kernel)| (g == f).then_some(kernel))
}

/// The attributes of `Log`, `Sin`, `Cos` and `Tan`.
const FUNCTION: &[rtm_core::Attribute] = &[Listable, NumericFunction, Protected];

/// A function of `rtm-num`: `Ok(None)` when it has no number for the
/// argument.
pub(crate) type Function = fn(&Number) -> Result<Option<Number>, NumError>;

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
fn log(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [z] => match numeric(e, z, Number::ln) {
            Some(outcome) => outcome,
            None if is_exact_zero(z) => infinite_failure(e),
            None => match log::exact(ev, z)? {
                Some(value) => Outcome::Value(value),
                None => Outcome::Unevaluated,
            },
        },
        [b, z] => log_base(ev, e, b, z)?,
        args => argument_range(system::Log, args.len(), 1, 2).into(),
    })
}

/// `Log[b, z]`: `Log[z]/Log[b]`, a machine number when both are numbers
/// and either is a machine number.
fn log_base(ev: &mut Evaluator<'_>, e: &Expr, b: &Expr, z: &Expr) -> eval::Result<Outcome> {
    if let (Some(base), Some(n)) = (b.as_number(), z.as_number())
        && !(base.is_exact() && n.is_exact())
    {
        if !(base.is_machine() || n.is_machine()) {
            return Ok(unavailable_call(e).into());
        }
        return Ok(match machine_log(base, n) {
            Ok(Some(value)) => Outcome::Value(Expr::number(value)),
            Ok(None) => unavailable_call(e).into(),
            Err(error) => number_failure(error, e).into(),
        });
    }
    match log::base(ev, b, z)? {
        Ok(Some(value)) => return Ok(Outcome::Value(value)),
        Ok(None) => {}
        Err(log::Indeterminate) => return Ok(indeterminate_failure(e)),
    }
    if is_exact_zero(b) || is_exact_zero(z) {
        return Ok(infinite_failure(e));
    }
    let log = |x: &Expr| Expr::normal(system::Log, [x.clone()]);
    let reciprocal = Expr::normal(system::Power, [log(b), Expr::number(-1)]);
    Ok(Outcome::Value(Expr::normal(
        system::Times,
        [log(z), reciprocal],
    )))
}

fn is_exact_zero(x: &Expr) -> bool {
    x.as_number().is_some_and(|n| n.is_exact() && n.is_zero())
}

/// A finite argument with an infinite value: `Log[0]`. Mathematica's
/// `-Infinity` is a limit, which `Limit` will give.
fn infinite_failure(e: &Expr) -> Outcome {
    Failure::new(system::General, "infy", [e.clone()]).into()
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
fn sin(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    trigonometric(ev, e, Trig::Sin, Number::sin)
}

/// `Cos[x]`.
fn cos(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    trigonometric(ev, e, Trig::Cos, Number::cos)
}

/// `Tan[x]`.
fn tan(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    trigonometric(ev, e, Trig::Tan, Number::tan)
}

/// `f[x]` for `Sin`, `Cos` and `Tan`: a number for an inexact `x`, else
/// the exact rules of `trig.rs`.
fn trigonometric(
    ev: &mut Evaluator<'_>,
    e: &Expr,
    f: Trig,
    function: Function,
) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [x] => match numeric(e, x, function) {
            Some(outcome) => outcome,
            None => trig::exact(ev, f, e, x)?.unwrap_or(Outcome::Unevaluated),
        },
        args => argument_count(f.symbol(), args.len(), 1).into(),
    })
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
