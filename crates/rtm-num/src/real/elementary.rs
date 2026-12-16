// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Elementary functions of machine reals (Phase 2, step 8e).
//!
//! Values come from the `libm` crate, a Rust port of musl's: the same
//! digits on every platform, within an ulp but not always correctly
//! rounded. A result beyond the range of normal `f64`s becomes a big real
//! with 53 bits, as for arithmetic: `e^x` is `2^k e^r` with `k` the nearest
//! integer to `x / log 2`, `r = x - k log 2` computed with `log 2` to
//! [`WIDE`] bits, `e^r` from `libm` and the power of 2 exact.

use std::sync::OnceLock;

use dashu_float::round::mode::HalfEven;
use dashu_float::{Context, FBig};
use dashu_int::IBig;

use super::{Mid, Precision, Real, exact_mid, machine, with_precision};
use crate::error::NumError;

/// The working precision of out-of-range results: enough for `x / log 2`
/// to give the integer `k` and the remainder `r` exactly to an `f64` for
/// every `|x|` below `2^63`.
const WIDE: usize = 192;

type Float = FBig<HalfEven, 2>;

/// `e^x`.
///
/// # Errors
///
/// [`NumError::Overflow`] or [`NumError::Underflow`] when the result lies
/// beyond the range of big reals, about `2^(±2^63)`.
pub(crate) fn exp(x: f64) -> Result<Real, NumError> {
    let r = libm::exp(x);
    if let Some(r) = in_range(r) {
        return Ok(r);
    }
    scaled_exp(Float::from_repr(super::exact_f64(x), Context::new(WIDE)))
}

/// `log x` for `x > 0`.
pub(crate) fn ln(x: f64) -> Real {
    debug_assert!(x > 0.0);
    machine(libm::log(x)).expect("the logarithm of a normal f64 is normal or 0")
}

/// `sin x`.
pub(crate) fn sin(x: f64) -> Real {
    Real::from_f64(libm::sin(x)).expect("finite")
}

/// `cos x`.
pub(crate) fn cos(x: f64) -> Real {
    Real::from_f64(libm::cos(x)).expect("finite")
}

/// `tan x`. Never infinite: no `f64` is an odd multiple of `π/2`.
pub(crate) fn tan(x: f64) -> Real {
    Real::from_f64(libm::tan(x)).expect("finite")
}

/// `atan2(y, x)`, the argument of `x + y I`, in `(-π, π]`.
pub(crate) fn atan2(y: f64, x: f64) -> Real {
    Real::from_f64(libm::atan2(y, x)).expect("finite")
}

/// `(cosh x, sinh x)`; beyond the `f64` range both are `e^|x| / 2` up to
/// sign, `e^-|x|` being far below their last bit there.
///
/// # Errors
///
/// As for [`exp`].
pub(crate) fn cosh_sinh(x: f64) -> Result<(Real, Real), NumError> {
    let (c, s) = (libm::cosh(x), libm::sinh(x));
    if let (Some(c), Some(s)) = (in_range(c), Real::from_f64(s)) {
        return Ok((c, s));
    }
    let half = exp(x.abs())?.checked_mul(&Real::from_f64(0.5).expect("0.5"))?;
    let s = if x < 0.0 { -&half } else { half.clone() };
    Ok((half, s))
}

/// `x^y` for `x > 0`, as a machine real: the operands are machine reals,
/// or big reals out of the `f64` range that stand for them.
///
/// # Errors
///
/// As for [`exp`].
pub(crate) fn pow(x: &Real, y: &Real) -> Result<Real, NumError> {
    debug_assert!(x.is_positive());
    if let (Some(a), Some(b)) = (x.as_machine(), y.as_machine()) {
        let r = libm::pow(a, b);
        if let Some(r) = in_range(r) {
            return Ok(r);
        }
    }
    // Out of range: y log x to WIDE bits, then e^(y log x).
    let ctx = Context::<HalfEven>::new(WIDE);
    let log = ctx
        .ln(&exact_mid(x), None)
        .map_err(|_| NumError::Overflow)?
        .value();
    let t = ctx
        .mul(log.repr(), &exact_mid(y))
        .map_err(|_| NumError::Overflow)?
        .value();
    scaled_exp(t)
}

/// `e^t` for a `t` known to [`WIDE`] bits, rounded to 53 bits: a machine
/// real if it fits, otherwise a big real.
fn scaled_exp(t: Float) -> Result<Real, NumError> {
    let ctx = Context::<HalfEven>::new(WIDE);
    let ln2 = ln2();
    let k = ctx
        .div(t.repr(), ln2.repr())
        .map_err(|_| NumError::Overflow)?
        .value()
        .round()
        .to_int()
        .value();
    // Beyond 2^62 the result lies outside the range of big reals.
    let Ok(k) = i64::try_from(&k) else {
        return Err(if t.repr().significand() > &IBig::ZERO {
            NumError::Overflow
        } else {
            NumError::Underflow
        });
    };
    if k.unsigned_abs() > 1 << 62 {
        return Err(if k > 0 {
            NumError::Overflow
        } else {
            NumError::Underflow
        });
    }
    let kl = ctx
        .mul(ln2.repr(), &Mid::new(IBig::from(k), 0))
        .map_err(|_| NumError::Overflow)?
        .value();
    let r = ctx
        .sub(t.repr(), kl.repr())
        .map_err(|_| NumError::Overflow)?
        .value()
        .to_f64()
        .value();
    let m = super::exact_f64(libm::exp(r));
    let exponent = isize::try_from(k).map_err(|_| NumError::Overflow)?;
    let mid = Mid::new(m.significand().clone(), m.exponent() + exponent);
    Ok(with_precision(mid, Precision::Machine))
}

/// `log 2` to [`WIDE`] bits.
fn ln2() -> &'static Float {
    static LN2: OnceLock<Float> = OnceLock::new();
    LN2.get_or_init(|| {
        let ctx = Context::<HalfEven>::new(WIDE + 64);
        let two = Mid::new(IBig::from(2), 0);
        ctx.ln(&two, None)
            .expect("log 2")
            .value()
            .with_precision(WIDE)
            .value()
    })
}

/// `r` as a machine real if it is a normal `f64`; `None` when it
/// overflowed or underflowed (the callers never expect 0).
fn in_range(r: f64) -> Option<Real> {
    if r.is_normal() { machine(r) } else { None }
}

#[cfg(test)]
mod tests;
