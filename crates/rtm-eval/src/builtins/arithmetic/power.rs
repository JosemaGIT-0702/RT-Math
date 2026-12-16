// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Power` and `Sqrt` (RFC 0007, "Numbers and arithmetic").
//!
//! The rules Mathematica applies automatically (checked against
//! Mathematica 15):
//!
//! - `Power[]` is 1, `Power[x]` is `x`, and `Power[a, b, c]` is
//!   `Power[a, Power[b, c]]`; `Sqrt[x]` is `Power[x, 1/2]`;
//! - `x^0` is 1 (`x^0.` is `1.`), `x^1` is `x`, `1^x` is 1 (`1.^x` is
//!   `1.`), `(1/2)^x` is `2^(-x)`, and numbers raise to numbers as
//!   `rtm-num` does, roots in Mathematica's form (`roots.rs`), inexact
//!   exponents to machine numbers (`2^0.5`, `(-8.)^(1/3)`);
//! - `(x^a)^n` is `x^(a n)` and `(x y)^n` is `x^n y^n`, both for an
//!   integer `n` only;
//! - a positive number factor comes out of any other power:
//!   `(2 x)^(1/2)` is `Sqrt[2] Sqrt[x]`, `(2 x)^a` is `2^a x^a`,
//!   `(-2 x)^(1/2)` is `Sqrt[2] Sqrt[-x]`;
//! - infinities: `Infinity^2` is `Infinity`, `Infinity^-1` is 0,
//!   `2^Infinity` is `Infinity`, `(1/2)^Infinity` is 0, and the same for
//!   numeric operands from their machine values: `Pi^Infinity` is
//!   `Infinity`, `Infinity^-Pi` is 0 (see `numeric::machine_value`);
//! - exact powers of `E` (`exponential.rs`): `E^Log[x]` is `x`,
//!   `E^(Log[x] + y)` is `E^y x`, `E^(I Pi/2)` is `I`.
//!
//! Undefined results are failures (RFC 0002, deviation 4): `1/0` gives
//! `Power::infy`, `0^0` `Power::indet`, `Infinity^0` and `x^Infinity`
//! `Infinity::indet`. An exact power whose number would be larger than
//! `$MaxResultSize` gives ``General::maxsize`` before any of it is
//! computed (RFC 0007, "Resource limits"). A power of big reals with no
//! machine number, ``2^1.5`30``, gives `General::unavail` until Phase 3.

use rtm_core::{Expr, system};
use rtm_num::{NumError, Number};

use super::{changed, direction, indeterminate_failure};
use crate::builtins::numeric::magnitude as machine_magnitude;
use crate::builtins::numeric::{MARGIN, is_numeric, machine_value, numeric_power};
use crate::builtins::{MessageText, Outcome, error, unavailable_call};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count};

mod exponential;
pub(super) mod roots;
#[cfg(test)]
mod tests;

/// `Power`'s messages.
pub(super) const MESSAGES: &[MessageText] = &[
    error("infy", "Infinite expression `1` encountered."),
    error("indet", "Indeterminate expression `1` encountered."),
];

/// `Power[a, b, …]`.
pub(super) fn power(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [] => Outcome::Value(Expr::number(1)),
        [x] => Outcome::Value(x.clone()),
        [b, x] => match numeric_power(ev, e, b, x)? {
            Some(outcome) => outcome,
            None => match numeric_operands(ev, e, b, x)? {
                Some(outcome) => outcome,
                None => binary(ev, e, b, x),
            },
        },
        // Right to left: `a^b^c` is `a^(b^c)`.
        [b, rest @ ..] => Outcome::Value(Expr::normal(
            system::Power,
            [b.clone(), Expr::normal(system::Power, rest.iter().cloned())],
        )),
    })
}

/// The rules for numeric operands that are not numbers: powers of `E`
/// (`exponential.rs`), and infinite powers decided by machine values
/// (`Pi^Infinity` is `Infinity`, `Infinity^-Pi` is 0).
fn numeric_operands(
    ev: &mut Evaluator<'_>,
    e: &Expr,
    b: &Expr,
    x: &Expr,
) -> eval::Result<Option<Outcome>> {
    if let Some(d) = direction(b) {
        if x.as_number().is_none() && direction(x).is_none() && is_numeric(ev, x)? {
            return Ok(Some(numeric_infinite_base(ev, e, d, x)?));
        }
        return Ok(None);
    }
    if let Some(d) = direction(x) {
        if b.as_number().is_none() && is_numeric(ev, b)? {
            return Ok(Some(numeric_infinite_exponent(ev, e, b, d)?));
        }
        return Ok(None);
    }
    if b.as_symbol() == Some(system::E) && x.as_number().is_none() {
        return Ok(exponential::power_of_e(ev, x)?.map(|value| changed(value, e)));
    }
    Ok(None)
}

/// `DirectedInfinity[d]^x` for a numeric `x` other than a number, from
/// its machine value: as for a number (see [`infinite_base`]), and
/// unevaluated when the value cannot be trusted or is too near 0.
fn numeric_infinite_base(
    ev: &mut Evaluator<'_>,
    e: &Expr,
    d: &Expr,
    x: &Expr,
) -> eval::Result<Outcome> {
    let Some(value) = machine_value(ev, x)? else {
        return Ok(Outcome::Unevaluated);
    };
    if value.is_complex() {
        return Ok(indeterminate_failure(e));
    }
    if machine_magnitude(&value).is_none_or(|m| m < MARGIN) {
        return Ok(Outcome::Unevaluated);
    }
    if value.is_negative() {
        return Ok(Outcome::Value(Expr::number(0)));
    }
    if d.as_number().is_none() {
        return Ok(Outcome::Unevaluated);
    }
    let direction = Expr::normal(system::Power, [d.clone(), x.clone()]);
    Ok(Outcome::Value(Expr::normal(
        system::DirectedInfinity,
        [direction],
    )))
}

/// `b^DirectedInfinity[d]` for a numeric `b` other than a number, from its
/// machine value: as for a number (see [`infinite_exponent`]), and
/// unevaluated when `|b|` cannot be told from 1, or from 0 for
/// `-Infinity`.
fn numeric_infinite_exponent(
    ev: &mut Evaluator<'_>,
    e: &Expr,
    b: &Expr,
    d: &Expr,
) -> eval::Result<Outcome> {
    let reciprocal = match d.as_number() {
        Some(d) if d.is_one() => false,
        Some(d) if !d.is_complex() && d.is_negative() => true,
        _ => return Ok(indeterminate_failure(e)),
    };
    let Some(value) = machine_value(ev, b)? else {
        return Ok(Outcome::Unevaluated);
    };
    let Some(m) = machine_magnitude(&value) else {
        return Ok(Outcome::Unevaluated);
    };
    if (m - 1.0).abs() < MARGIN || (reciprocal && m < MARGIN) {
        return Ok(Outcome::Unevaluated);
    }
    Ok(if (m > 1.0) != reciprocal {
        if is_positive_real(&value) {
            Outcome::Value(Expr::normal(system::DirectedInfinity, [Expr::number(1)]))
        } else {
            infinite(e)
        }
    } else {
        Outcome::Value(Expr::number(0))
    })
}

/// `Sqrt[x]` is `Power[x, 1/2]`.
pub(super) fn sqrt(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [x] => Outcome::Value(Expr::normal(system::Power, [x.clone(), half()])),
        args => argument_count(system::Sqrt, args.len(), 1).into(),
    })
}

fn half() -> Expr {
    Expr::number(Number::ONE.checked_div(&Number::from(2)).expect("1/2"))
}

/// `b^x`, the call `e`.
fn binary(ev: &mut Evaluator<'_>, e: &Expr, b: &Expr, x: &Expr) -> Outcome {
    if let Some(d) = direction(b) {
        return infinite_base(e, d, x);
    }
    if let Some(d) = direction(x) {
        return infinite_exponent(e, b, d);
    }
    let Some(n) = x.as_number() else {
        // `1^x` is 1, `1.^x` is `1.`.
        if b.as_number().is_some_and(|b| b.is_one() && !b.is_complex()) {
            return Outcome::Value(b.clone());
        }
        // `(1/2)^x` is `2^(-x)`.
        if let Some(r) = b.as_number().and_then(Number::as_rational)
            && r.numer().is_one()
        {
            let exponent = Expr::normal(system::Times, [Expr::number(-1), x.clone()]);
            let base = Expr::number(Number::from(r.denom().clone()));
            return Outcome::Value(Expr::normal(system::Power, [base, exponent]));
        }
        if let Some(value) = power_of_power(b, x) {
            return Outcome::Value(value);
        }
        return factored(e, b, x);
    };
    if let Some(base) = b.as_number() {
        return numbers(ev, e, base, n);
    }
    if n.is_zero() {
        // `x^0` is 1, `x^0.` is `1.`.
        return Outcome::Value(Expr::number(n.checked_add(&Number::ONE).expect("0 + 1")));
    }
    if n.is_exact() && n.is_one() {
        return Outcome::Value(b.clone());
    }
    let integer = n.as_integer().is_some();
    if !integer && let Some(value) = power_of_power(b, x) {
        return Outcome::Value(value);
    }
    if integer
        && let [a, c] = b.args()
        && b.has_head(system::Power)
    {
        // `(a^c)^n` is `a^(c n)`.
        let exponent = Expr::normal(system::Times, [c.clone(), x.clone()]);
        return Outcome::Value(Expr::normal(system::Power, [a.clone(), exponent]));
    }
    if integer && b.has_head(system::Times) {
        // `(f g)^n` is `f^n g^n`.
        let powers = b
            .args()
            .iter()
            .map(|f| Expr::normal(system::Power, [f.clone(), x.clone()]));
        return Outcome::Value(Expr::normal(system::Times, powers));
    }
    factored(e, b, x)
}

/// `(c^s)^x` as `c^(s x)` for an exponent `x` other than an integer (an
/// integer one always multiplies), when that is the same number: for a
/// positive `c` and real `s`, and for a negative `c` and `|s| <= 1`, whose
/// `c^s` has the argument `π s`: `(2^(1/2))^x` is `2^(x/2)`,
/// `((-1)^(2/3))^(1/2)` is `(-1)^(1/3)`, as in Mathematica.
fn power_of_power(b: &Expr, x: &Expr) -> Option<Expr> {
    let [c, s] = b.args() else {
        return None;
    };
    if !b.has_head(system::Power) {
        return None;
    }
    let (c_number, s_number) = (c.as_number()?, s.as_number()?);
    if c_number.is_complex() || s_number.is_complex() {
        return None;
    }
    let same = c_number.is_positive()
        || s_number
            .abs()
            .ok()
            .flatten()
            .is_some_and(|a| a.checked_sub(&Number::ONE).is_ok_and(|d| !d.is_positive()));
    same.then(|| {
        let exponent = Expr::normal(system::Times, [s.clone(), x.clone()]);
        Expr::normal(system::Power, [c.clone(), exponent])
    })
}

/// `b^x` for a product `b` and an exponent `x` other than an integer: its
/// positive number factors come out, `(2 x)^a` is `2^a x^a`, as in
/// Mathematica. A negative number leaves its sign inside (`(-2 x)^(1/2)`
/// is `Sqrt[2] Sqrt[-x]`) and an imaginary one its unit (`(2 I x)^(1/2)`
/// is `Sqrt[2] Sqrt[I x]`).
fn factored(e: &Expr, b: &Expr, x: &Expr) -> Outcome {
    if !b.has_head(system::Times) {
        return Outcome::Unevaluated;
    }
    let mut outside: Vec<Expr> = Vec::new();
    let mut inside: Vec<Expr> = Vec::new();
    for f in b.args() {
        match f.as_number() {
            Some(c) => match magnitude(c) {
                Some((size, unit)) => {
                    outside.push(Expr::number(size));
                    if !(unit.is_one() && unit.is_exact()) {
                        inside.push(Expr::number(unit));
                    }
                }
                None => inside.push(f.clone()),
            },
            None if is_positive_power(f) => outside.push(f.clone()),
            None => inside.push(f.clone()),
        }
    }
    if outside.is_empty() {
        return Outcome::Unevaluated;
    }
    let rest = match inside.len() {
        0 => Expr::number(1),
        1 => inside.pop().expect("one factor"),
        _ => Expr::normal(system::Times, inside),
    };
    let powers = outside
        .into_iter()
        .chain([rest])
        .map(|f| Expr::normal(system::Power, [f, x.clone()]));
    changed(Expr::normal(system::Times, powers), e)
}

/// A number factor as its size, which comes out of a power, and the unit
/// that stays: `-2` is 2 and -1, `2 I` is 2 and `I`; `None` for ±1, ±`I`,
/// and other complex numbers.
fn magnitude(c: &Number) -> Option<(Number, Number)> {
    let (size, unit) = if !c.is_complex() {
        (
            c.abs().ok()??,
            if c.is_negative() {
                Number::MINUS_ONE
            } else {
                Number::ONE
            },
        )
    } else if c.re().is_zero() && c.re().is_exact() {
        let im = c.im();
        let unit = if im.is_negative() {
            -Number::i()
        } else {
            Number::i()
        };
        (im.abs().ok()??, unit)
    } else {
        return None;
    };
    (!size.is_one()).then_some((size, unit))
}

/// Whether `f` is a power of a positive number with a real exponent,
/// such as `Sqrt[2]`: a positive number itself.
fn is_positive_power(f: &Expr) -> bool {
    match f.args() {
        [b, x] if f.has_head(system::Power) => {
            b.as_number()
                .is_some_and(|b| !b.is_complex() && b.is_positive())
                && x.as_number().is_some_and(|x| !x.is_complex())
        }
        _ => false,
    }
}

/// `base^n` for two numbers.
fn numbers(ev: &mut Evaluator<'_>, e: &Expr, base: &Number, n: &Number) -> Outcome {
    if let Some(bytes) = exact_size(base, n)
        && bytes > ev.session.settings.max_result_size
    {
        let limit = rtm_num::Integer::from(ev.session.settings.max_result_size);
        return Failure::new(system::General, "maxsize", [e.clone(), Expr::number(limit)]).into();
    }
    match base.pow(n) {
        Ok(Some(value)) => Outcome::Value(Expr::number(value)),
        // An inexact 0 exponent: `2^0.` is `1.`.
        Ok(None) if n.is_zero() => {
            Outcome::Value(Expr::number(n.checked_add(&Number::ONE).expect("0 + 1")))
        }
        Ok(None) => match n.as_rational() {
            Some(r) if base.is_exact() => roots::root(e, base, r),
            // A big-real power without a machine number: ``2^1.5`30``.
            _ if !(base.is_exact() && n.is_exact()) => unavailable_call(e).into(),
            _ => Outcome::Unevaluated,
        },
        Err(error) => power_failure(error, e).into(),
    }
}

/// An estimate of the bytes of the exact number `base^n`, when it grows:
/// `None` for inexact numbers, whose size is their precision, and for
/// 0, ±1 and ±`I`, whose powers do not grow.
fn exact_size(base: &Number, n: &Number) -> Option<u64> {
    if !base.is_exact() || !n.is_exact() || n.is_complex() {
        return None;
    }
    let unit = if base.is_complex() {
        base.re().is_zero() && base.im().abs().ok()??.is_one()
    } else {
        base.is_zero() || base.abs().ok()??.is_one()
    };
    if unit {
        return None;
    }
    // Bits per unit of the exponent: those of the numerator and the
    // denominator; each part of a complex number has at most those of its
    // larger part and half a bit (|z| ≤ √2 max(|a|, |b|)).
    let base_bits = if base.is_complex() {
        2.0 * (bits(&base.re()).max(bits(&base.im())) + 0.5)
    } else {
        bits(base)
    };
    let exponent = match n.as_rational() {
        Some(q) => size(q.numer()) / size(q.denom()),
        None => size(n.as_integer()?),
    };
    let bits = base_bits * exponent;
    Some(if bits >= u64::MAX as f64 {
        u64::MAX
    } else {
        bits as u64 / 8
    })
}

/// log₂ of the numerator and of the denominator of an exact real, added.
fn bits(x: &Number) -> f64 {
    match (x.as_integer(), x.as_rational()) {
        (Some(i), _) => log2(i),
        (_, Some(q)) => log2(q.numer()) + log2(q.denom()),
        _ => 0.0,
    }
}

/// log₂ |i|, from its bit length when it is too large for an `f64`; 0 for
/// 0.
fn log2(i: &rtm_num::Integer) -> f64 {
    match i.to_i64() {
        Some(0) => 0.0,
        Some(v) => (v.unsigned_abs() as f64).log2(),
        None => i.bit_len() as f64,
    }
}

/// |i| as an `f64`, roughly when it is large.
fn size(i: &rtm_num::Integer) -> f64 {
    log2(i).exp2()
}

/// The failure of `e`, a power of numbers that got `error`: `1/0` gives
/// `Power::infy`, `0^0` `Power::indet`, as in Mathematica.
fn power_failure(error: NumError, e: &Expr) -> Failure {
    match error {
        NumError::Indeterminate => Failure::new(system::Power, "indet", [e.clone()]),
        other => super::number_failure(other, e),
    }
}

/// `DirectedInfinity[d]^x`: a positive real power is the infinity in
/// direction `d^x` (`(-Infinity)^(1/2)` is `DirectedInfinity[I]`), a
/// negative one is 0, and any other is indeterminate. A symbolic
/// direction waits for `Sign`.
fn infinite_base(e: &Expr, d: &Expr, x: &Expr) -> Outcome {
    if let Some(dx) = direction(x) {
        return match dx.as_number() {
            // `Infinity^Infinity` is Mathematica's `ComplexInfinity`.
            Some(n) if is_positive_real(n) => infinite(e),
            Some(n) if !n.is_complex() => Outcome::Value(Expr::number(0)),
            _ => indeterminate_failure(e),
        };
    }
    let Some(n) = x.as_number() else {
        return indeterminate_failure(e);
    };
    if n.is_complex() || n.is_zero() {
        return indeterminate_failure(e);
    }
    if n.is_negative() {
        return Outcome::Value(Expr::number(0));
    }
    if d.as_number().is_none() {
        return Outcome::Unevaluated;
    }
    let direction = Expr::normal(system::Power, [d.clone(), x.clone()]);
    Outcome::Value(Expr::normal(system::DirectedInfinity, [direction]))
}

/// `b^DirectedInfinity[d]` for a finite `b`: for a number `b` and
/// `Infinity`, `Infinity` if `b > 1`, 0 if `|b| < 1`, and Mathematica's
/// `ComplexInfinity` for other `|b| > 1`; `-Infinity` raises `1/b`
/// instead. Any other base or direction is indeterminate.
fn infinite_exponent(e: &Expr, b: &Expr, d: &Expr) -> Outcome {
    let Some(base) = b.as_number() else {
        return indeterminate_failure(e);
    };
    let base = match d.as_number() {
        Some(d) if d.is_one() => base.clone(),
        Some(d) if !d.is_complex() && d.is_negative() => {
            if base.is_zero() {
                return infinite(e);
            }
            match base.recip() {
                Ok(r) => r,
                Err(error) => return power_failure(error, e).into(),
            }
        }
        _ => return indeterminate_failure(e),
    };
    if base.is_zero() {
        return Outcome::Value(Expr::number(0));
    }
    match compare_to_one(&base) {
        Ok(core::cmp::Ordering::Less) => Outcome::Value(Expr::number(0)),
        Ok(core::cmp::Ordering::Greater) if is_positive_real(&base) => {
            Outcome::Value(Expr::normal(system::DirectedInfinity, [Expr::number(1)]))
        }
        Ok(core::cmp::Ordering::Greater) => infinite(e),
        Ok(core::cmp::Ordering::Equal) => indeterminate_failure(e),
        Err(error) => power_failure(error, e).into(),
    }
}

/// How `|n|` compares with 1.
fn compare_to_one(n: &Number) -> Result<core::cmp::Ordering, NumError> {
    let square = n
        .re()
        .checked_mul(&n.re())?
        .checked_add(&n.im().checked_mul(&n.im())?)?;
    let difference = square.checked_sub(&Number::ONE)?;
    Ok(difference.signum().unwrap_or(0).cmp(&0))
}

fn is_positive_real(n: &Number) -> bool {
    !n.is_complex() && n.is_positive()
}

/// The failure of `e`, an infinity of no direction: Mathematica's
/// `ComplexInfinity`, with `Power::infy`.
fn infinite(e: &Expr) -> Outcome {
    Failure::new(system::Power, "infy", [e.clone()]).into()
}
