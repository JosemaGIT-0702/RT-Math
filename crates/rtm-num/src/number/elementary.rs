// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Elementary functions of machine numbers, and powers with inexact
//! exponents (Phase 2, step 8e).
//!
//! Real values come from `libm` (see `real::elementary`); complex ones from
//! the standard formulas on them:
//!
//! - `e^(a + b I) = e^a (cos b + I sin b)`;
//! - `log z = log |z| + I arg z`, with `arg z` in `(-π, π]`;
//! - `sin (a + b I) = sin a cosh b + I cos a sinh b`, and `cos` alike;
//! - `tan z`, as musl's `ctan`: through `tanh`, with `1 ± I` and an
//!   exponentially small remainder beyond `|Im z| >= 22`;
//! - `z^w = e^(w log z)`; for a negative real base `x` and a real exponent
//!   `y`, `|x|^y` times `(-1)^y` when `y` is a whole number, and times
//!   `cos πy + I sin πy` when `y` is an exact fraction.
//!
//! Out-of-range parts become big reals with 53 bits, as everywhere. Exact
//! numbers and big reals give `Ok(None)`: the evaluator writes exact values
//! itself, and big reals wait for Phase 3.

use super::complex::{self, from_parts, machine_abs, machine_parts};
use super::{Number, Repr};
use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;
use crate::real::{Precision, Real, elementary as real};

/// A machine number, read as `f64`s.
enum Machine {
    Real(f64),
    Complex(f64, f64),
}

/// `n` as a machine number, if it is one.
fn machine(n: &Number) -> Option<Machine> {
    match &n.0 {
        Repr::Real(x) => x.as_machine().map(Machine::Real),
        Repr::MachineComplex(_) => {
            let (re, im) = machine_parts(n).expect("machine parts");
            Some(Machine::Complex(re, im))
        }
        _ => None,
    }
}

/// A machine complex number from parts computed in `f64`, if both are
/// valid machine parts (0 or normal): the fast way, tried before the
/// careful one with overflow and underflow.
fn fast(re: Option<f64>, im: Option<f64>) -> Option<Number> {
    let valid = |x: f64| x == 0.0 || x.is_normal();
    match (re, im) {
        (Some(re), Some(im)) if valid(re) && valid(im) => Some(complex::machine(re, im)),
        _ => None,
    }
}

/// `x y`, if it neither overflowed nor underflowed.
fn product(x: f64, y: f64) -> Option<f64> {
    let p = x * y;
    (p.is_normal() || (p == 0.0 && (x == 0.0 || y == 0.0))).then_some(p)
}

impl Number {
    /// `e^self`, like `Exp`, for a machine number; `Ok(None)` for exact
    /// numbers and big reals.
    ///
    /// # Errors
    ///
    /// [`NumError::Overflow`] or [`NumError::Underflow`] when a part lies
    /// beyond the range of big reals, about `2^(±2^63)`.
    pub fn exp(&self) -> Result<Option<Number>, NumError> {
        match machine(self) {
            Some(Machine::Real(x)) => Ok(Some(Number::from(real::exp(x)?))),
            Some(Machine::Complex(a, b)) => {
                // e^a must not have overflowed or underflowed itself.
                let e = libm::exp(a);
                if e.is_normal()
                    && let Some(z) = fast(product(e, libm::cos(b)), product(e, libm::sin(b)))
                {
                    return Ok(Some(z));
                }
                let m = real::exp(a)?;
                let re = m.checked_mul(&real::cos(b))?;
                let im = m.checked_mul(&real::sin(b))?;
                Ok(Some(parts(re, im)))
            }
            None => Ok(None),
        }
    }

    /// The natural logarithm, like `Log`, for a machine number; `Ok(None)`
    /// for exact numbers and big reals. A negative number has a complex
    /// logarithm: `log(-1.) == 0. + π I`.
    ///
    /// # Errors
    ///
    /// [`NumError::Indeterminate`] for 0, as `Log[0.]` in Mathematica.
    pub fn ln(&self) -> Result<Option<Number>, NumError> {
        match machine(self) {
            Some(Machine::Real(0.0) | Machine::Complex(0.0, 0.0)) => Err(NumError::Indeterminate),
            Some(Machine::Real(x)) if x > 0.0 => Ok(Some(Number::from(real::ln(x)))),
            Some(Machine::Real(x)) => Ok(Some(parts(real::ln(-x), real::atan2(0.0, x)))),
            Some(Machine::Complex(a, b)) => {
                let re = ln_abs(a, b);
                if let Some(z) = fast(re.as_machine(), Some(libm::atan2(b, a))) {
                    return Ok(Some(z));
                }
                Ok(Some(parts(re, real::atan2(b, a))))
            }
            None => Ok(None),
        }
    }

    /// The sine, like `Sin`, for a machine number; `Ok(None)` for exact
    /// numbers and big reals.
    ///
    /// # Errors
    ///
    /// As for [`exp`](Self::exp), for complex numbers far from the real
    /// axis.
    pub fn sin(&self) -> Result<Option<Number>, NumError> {
        match machine(self) {
            Some(Machine::Real(x)) => Ok(Some(Number::from(real::sin(x)))),
            Some(Machine::Complex(a, b)) => {
                let (sa, ca) = (libm::sin(a), libm::cos(a));
                let (ch, sh) = (libm::cosh(b), libm::sinh(b));
                if let Some(z) = fast(product(sa, ch), product(ca, sh)) {
                    return Ok(Some(z));
                }
                let (ch, sh) = real::cosh_sinh(b)?;
                let re = real::sin(a).checked_mul(&ch)?;
                let im = real::cos(a).checked_mul(&sh)?;
                Ok(Some(parts(re, im)))
            }
            None => Ok(None),
        }
    }

    /// The cosine, like `Cos`. See [`sin`](Self::sin).
    ///
    /// # Errors
    ///
    /// As for [`sin`](Self::sin).
    pub fn cos(&self) -> Result<Option<Number>, NumError> {
        match machine(self) {
            Some(Machine::Real(x)) => Ok(Some(Number::from(real::cos(x)))),
            Some(Machine::Complex(a, b)) => {
                let (sa, ca) = (libm::sin(a), libm::cos(a));
                let (ch, sh) = (libm::cosh(b), libm::sinh(b));
                if let Some(z) = fast(product(ca, ch), product(sa, sh).map(|p| -p)) {
                    return Ok(Some(z));
                }
                let (ch, sh) = real::cosh_sinh(b)?;
                let re = real::cos(a).checked_mul(&ch)?;
                let im = -real::sin(a).checked_mul(&sh)?;
                Ok(Some(parts(re, im)))
            }
            None => Ok(None),
        }
    }

    /// The tangent, like `Tan`. See [`sin`](Self::sin).
    ///
    /// # Errors
    ///
    /// As for [`sin`](Self::sin).
    pub fn tan(&self) -> Result<Option<Number>, NumError> {
        match machine(self) {
            Some(Machine::Real(x)) => Ok(Some(Number::from(real::tan(x)))),
            Some(Machine::Complex(a, b)) => {
                // tan(a + b I) = -I tanh(-b + a I): with tanh(x + y I) =
                // X + Y I, that is Y - X I.
                let (x, y) = tanh(-b, a)?;
                if let Some(z) = fast(y.as_machine(), x.as_machine().map(|x| -x)) {
                    return Ok(Some(z));
                }
                Ok(Some(parts(y, -x)))
            }
            None => Ok(None),
        }
    }
}

/// `tanh(x + y I)` as `(re, im)`, as musl's `ctanh`.
fn tanh(x: f64, y: f64) -> Result<(Real, Real), NumError> {
    let machine = |v: f64| Real::from_f64(v).expect("finite");
    if x.abs() < 22.0 {
        // The fast way, when nothing overflows or underflows.
        let normal = |v: f64| v == 0.0 || v.is_normal();
        let t = libm::tan(y);
        let beta = 1.0 + t * t;
        let s = libm::sinh(x);
        let denom = 1.0 + beta * s * s;
        let (re, im) = (beta * (1.0 + s * s).sqrt() * s / denom, t / denom);
        if normal(re) && normal(im) && (im != 0.0 || t == 0.0) && (re != 0.0 || s == 0.0) {
            return Ok((machine(re), machine(im)));
        }
    }
    if x.abs() >= 22.0 {
        // tanh is ±1 to the last bit; the imaginary part is
        // 4 sin y cos y e^(-2|x|).
        let small = real::exp(-2.0 * x.abs())?;
        let im = machine(4.0 * libm::sin(y) * libm::cos(y)).checked_mul(&small)?;
        return Ok((machine(1f64.copysign(x)), im));
    }
    let t = libm::tan(y);
    let beta = 1.0 + t * t;
    let s = libm::sinh(x);
    let rho = (1.0 + s * s).sqrt();
    let denom = machine(1.0 + beta * s * s);
    let re = machine(beta * rho * s).checked_div(&denom)?;
    let im = machine(t).checked_div(&denom)?;
    Ok((re, im))
}

/// `log |a + b I|` for parts not both 0: the logarithm of the modulus,
/// or, when that overflows, `log m + log(1 + (n/m)^2) / 2` with `m` and
/// `n` the larger and smaller of `|a|` and `|b|`.
fn ln_abs(a: f64, b: f64) -> Real {
    if let Some(h) = machine_abs(a, b) {
        return real::ln(h);
    }
    let (m, n) = (a.abs().max(b.abs()), a.abs().min(b.abs()));
    let q = n / m;
    Real::from_f64(libm::log(m) + 0.5 * libm::log1p(q * q)).expect("finite")
}

/// The complex number with these parts.
fn parts(re: Real, im: Real) -> Number {
    from_parts(Number::from(re), Number::from(im))
}

// --- Powers ----------------------------------------------------------------

/// Does `base^exp` belong here? When the exponent is inexact and either is
/// a machine number (machine numbers win); for a machine base and an exact
/// complex exponent; and for roots of degree 3 and above of negative or
/// complex machine numbers.
///
/// It runs before every power, so it looks at the representations only.
#[inline]
pub(super) fn takes(base: &Number, exp: &Number) -> bool {
    match &exp.0 {
        Repr::Integer(_) => false,
        Repr::Rational(e) => {
            base.is_machine()
                && (matches!(base.0, Repr::MachineComplex(_)) || base.is_negative())
                && e.denom().to_u64() != Some(2)
        }
        Repr::Real(x) => x.is_machine() || base.is_machine(),
        Repr::MachineComplex(_) => true,
        // An exact complex exponent, or one with big-real parts.
        Repr::Complex(_) => base.is_machine(),
    }
}

/// `base^exp` for the cases [`takes`] accepts: a machine number.
pub(super) fn pow(base: &Number, exp: &Number) -> Result<Option<Number>, NumError> {
    if base.is_zero() {
        // 0^w is 0 for Re w > 0, and undefined otherwise.
        let sign = exp.re().signum().expect("a real part");
        NumError::check_power(true, sign.cmp(&0))?;
        let zero = Real::from_f64(0.0).expect("0");
        return Ok(Some(if exp.is_complex() {
            parts(zero.clone(), zero)
        } else {
            Number::from(zero)
        }));
    }
    let (b, e) = (to_machine(base), to_machine(exp));
    if !(b.is_complex() || e.is_complex()) {
        let (x, y) = (b.as_real().expect("real"), e.as_real().expect("real"));
        if x.is_positive() {
            return Ok(Some(Number::from(real::pow(x, y)?)));
        }
        let m = |y: &Number| -> Result<Real, NumError> {
            let r = (-&b).pow(y)?.expect("a positive base has real powers");
            Ok(r.as_real().expect("a real power").clone())
        };
        if let Some(odd) = whole(y) {
            let m = m(&e)?;
            return Ok(Some(Number::from(if odd { -m } else { m })));
        }
        let pi = core::f64::consts::PI;
        if let Repr::Rational(f) = &exp.0 {
            // An exact angle: (-8.)^(1/3) == 2 (cos π/3 + I sin π/3).
            return polar(m(exp)?, pi * turn(f)).map(Some);
        }
        if let Some(y) = y.as_machine() {
            // As in Mathematica, |x|^y (cos πy + I sin πy) with πy in f64:
            // (-2.)^2.5 == 5.66 (cos 7.853981633974483 + I sin …), whose real
            // part is 1.73*^-15. Better than e^(y log x) for a large y.
            return polar(m(&e)?, pi * y).map(Some);
        }
    }
    // e^(w log z).
    let log = b.ln()?.expect("a machine number");
    let t = e.checked_mul(&log)?;
    match t.exp()? {
        Some(r) => Ok(Some(r)),
        // w log z beyond the range of f64: far beyond that of big reals.
        None if t.re().is_positive() => Err(NumError::Overflow),
        None => Err(NumError::Underflow),
    }
}

/// `m (cos θ + I sin θ)`.
fn polar(m: Real, angle: f64) -> Result<Number, NumError> {
    let re = m.checked_mul(&real::cos(angle))?;
    let im = m.checked_mul(&real::sin(angle))?;
    Ok(parts(re, im))
}

/// `n` as a machine number: its machine parts, or big reals with 53 bits
/// for parts beyond the `f64` range.
pub(super) fn to_machine(n: &Number) -> Number {
    if n.is_complex() {
        return from_parts(machine_part(&n.re()), machine_part(&n.im()));
    }
    machine_part(n)
}

/// A real number at machine precision. Small integers, and fractions of
/// them, convert exactly or with one correctly rounded division.
fn machine_part(n: &Number) -> Number {
    const EXACT: i64 = 1 << 53;
    let small = |i: &Integer| i.to_i64().filter(|v| v.abs() <= EXACT);
    let fast = match &n.0 {
        Repr::Integer(i) => small(i).map(|v| v as f64),
        Repr::Rational(r) => match (small(r.numer()), small(r.denom())) {
            (Some(p), Some(q)) => Some(p as f64 / q as f64),
            _ => None,
        },
        _ => None,
    };
    if let Some(x) = fast.and_then(Real::from_f64) {
        return Number::from(x);
    }
    Number::from(match n.as_real() {
        Some(x) => x.to_precision(Precision::Machine),
        None => Real::from_rational(&n.rational(), Precision::Machine),
    })
}

/// `Some(odd)` if `y` is a whole number; every real beyond `2^53` is one,
/// and even.
fn whole(y: &Real) -> Option<bool> {
    match y.as_machine() {
        Some(v) if v.fract() == 0.0 => Some(v.abs() < 2f64.powi(53) && (v / 2.0).fract() != 0.0),
        Some(_) => None,
        None => Some(false),
    }
}

/// `f` modulo 2, as the nearest `f64`: the angle of `(-1)^f` in units of
/// `π`, reduced exactly.
fn turn(f: &Rational) -> f64 {
    let two_q = f.denom() * Integer::from(2);
    let p = f.numer().rem_floor(&two_q).expect("2q > 0");
    let r = Rational::new(p, f.denom().clone()).expect("q > 0");
    Real::from_rational(&r, Precision::Machine)
        .to_f64()
        .expect("a fraction in [0, 2) is in range")
}

#[cfg(test)]
mod tests;
