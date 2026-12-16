// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Powers of complex numbers, and square roots of negative numbers
//! (RFC 0001, "Complex numbers"; Phase 2 step 2c).
//!
//! - Exact numbers: exact Gaussian powers, and `z^(p/q)` when the principal
//!   `q`-th root is a Gaussian rational (`(3 + 4 I)^(1/2) == 2 + I`,
//!   `(2 + 11 I)^(1/3) == 2 + I`).
//! - Big-real parts: each part correctly rounded.
//! - Machine parts: the standard formulas, built only from IEEE operations
//!   (`+`, `*`, fused multiply-add, `sqrt`), so that every platform gives the
//!   same digits; out of range, the exact value rounded to 53 bits.
//!
//! Other roots of exact numbers stay symbolic. With a machine number
//! involved, inexact or complex exponents and roots of higher degree go to
//! `number::elementary`; with big reals they need Phase 3 and give no
//! result yet, except for the bases 0 and 1.

use super::{
    Number, Repr, big_bits, exact, from_parts, is_exact_zero, machine, machine_div, machine_mul,
    parts, rational, valid,
};
use crate::error::NumError;
use crate::gaussian;
use crate::integer::Integer;
use crate::rational::Rational;
use crate::real::{self, Precision, Real};

/// `base^exp` where `base` or `exp` is complex.
pub(in crate::number) fn pow(base: &Number, exp: &Number) -> Result<Option<Number>, NumError> {
    if exp.is_complex() {
        return complex_exponent(base, exp);
    }
    NumError::check_power(base.is_zero(), exp.signum().expect("real exponent").cmp(&0))?;
    match &exp.0 {
        Repr::Integer(n) => pow_integer(base, n).map(Some),
        Repr::Rational(e) if e.denom().to_u64() == Some(2) => pow_half(base, e.numer()),
        Repr::Rational(e) if base.is_exact() => pow_root(base, e),
        _ => Ok(None),
    }
}

/// `z^(p/q)` for an exact complex `z` and `q > 2`: the principal `q`-th
/// root to the power `p`, when the root is a Gaussian rational:
/// `(2 + 11 I)^(2/3) == 3 + 4 I`.
fn pow_root(z: &Number, e: &Rational) -> Result<Option<Number>, NumError> {
    let Some(q) = e.denom().to_u64().and_then(|q| usize::try_from(q).ok()) else {
        return Ok(None);
    };
    let (re, im) = parts(z);
    let Some((x, y)) = gaussian::root(&rational(&re), &rational(&im), q) else {
        return Ok(None);
    };
    pow_integer(&from_parts(Number::from(x), Number::from(y)), e.numer()).map(Some)
}

/// `x^(p/2)` for a negative real `x` and odd `p`: `I^p |x|^(p/2)`, as in
/// Mathematica: `(-4)^(1/2) == 2 I`, `(-4.)^(1/2) == 0. + 2. I`,
/// ``(-4.`30)^(1/2) == 2.`30 I``.
pub(in crate::number) fn negative_half_pow(
    x: &Number,
    e: &Rational,
) -> Result<Option<Number>, NumError> {
    let Some(m) = (-x).pow(&Number::from(e.clone()))? else {
        return Ok(None);
    };
    let im = if quarter(e.numer()) == 1 { m } else { -m };
    Ok(Some(from_parts(Number::ZERO, im)))
}

/// `n mod 4`.
fn quarter(n: &Integer) -> u8 {
    let r = n.ibig().as_ref() % dashu_int::IBig::from(4);
    u8::try_from(&((r + dashu_int::IBig::from(4)) % dashu_int::IBig::from(4))).expect("0..4")
}

/// `base^exp` for a complex `exp` and no machine number (those go to
/// `number::elementary`): only `0^z` and `1^z` have values before Phase
/// 3. `0^z` is 0 for `Re z > 0` (with exact numbers), and
/// undefined otherwise: `0^I` is indeterminate, `0^(-1 + I)` infinite.
fn complex_exponent(base: &Number, exp: &Number) -> Result<Option<Number>, NumError> {
    let re = exp.re();
    if base.is_zero() {
        NumError::check_power(true, re.signum().expect("real part").cmp(&0))?;
        return Ok((base.is_exact() && exp.is_exact()).then_some(Number::ZERO));
    }
    Ok((base.is_exact() && base.is_one() && exp.is_exact()).then_some(Number::ONE))
}

/// The lowest precision among the big-real parts of `z`.
fn precision(re: &Number, im: &Number) -> Precision {
    let bits = [re, im]
        .into_iter()
        .filter_map(big_bits)
        .min()
        .expect("a big part");
    Precision::Bits(core::num::NonZeroU32::new(bits).expect("bits > 0"))
}

/// `1` with the type of `z`: `z^0`. A machine `z` gives `1. + 0. I`, as in
/// Mathematica; a big one gives `1 + 0 I` at its precision, as `x^0` does
/// for big reals.
fn one_like(z: &Number) -> Number {
    match &z.0 {
        Repr::MachineComplex(_) => machine(1.0, 0.0),
        Repr::Complex(_) if !z.is_exact() => {
            let (re, im) = parts(z);
            let p = precision(&re, &im);
            let at = |n: &Integer| Number::from(Real::from_integer(n, p));
            from_parts(at(&Integer::ONE), at(&Integer::ZERO))
        }
        _ => Number::ONE,
    }
}

/// `z^n` for a complex `z`.
fn pow_integer(z: &Number, n: &Integer) -> Result<Number, NumError> {
    if n.is_zero() {
        return Ok(one_like(z));
    }
    if let Repr::MachineComplex(m) = z.0
        && let Some((x, y)) = machine_pow(m.re, m.im, n)
    {
        return Ok(machine(x, y));
    }
    let (re, im) = parts(z);
    if z.is_exact() {
        let (re, im) = gaussian::pow(&rational(&re), &rational(&im), n)?;
        return Ok(from_parts(Number::from(re), Number::from(im)));
    }
    if let Repr::MachineComplex(_) = z.0 {
        let (x, y) = real::complex_pow(&exact(&re), &exact(&im), n, Precision::Machine)?;
        return Ok(from_parts(Number::from(x), Number::from(y)));
    }
    if is_exact_zero(&re) {
        // (b I)^n = b^n I^n, with an exact 0 part.
        let m = im
            .pow(&Number::from(n.clone()))?
            .expect("integer powers of reals exist");
        return Ok(match quarter(n) {
            0 => m,
            1 => from_parts(Number::ZERO, m),
            2 => -m,
            _ => from_parts(Number::ZERO, -m),
        });
    }
    let (x, y) = real::complex_pow(&exact(&re), &exact(&im), n, precision(&re, &im))?;
    Ok(from_parts(Number::from(x), Number::from(y)))
}

/// `z^(p/2)` for a complex `z` and odd `p`: the principal square root to
/// the power `p`.
fn pow_half(z: &Number, p: &Integer) -> Result<Option<Number>, NumError> {
    if let Repr::MachineComplex(m) = z.0
        && let Some((x, y)) = machine_sqrt(m.re, m.im)
        && let Some((x, y)) = if p.is_one() {
            Some((x, y))
        } else {
            machine_pow(x, y, p)
        }
    {
        return Ok(Some(machine(x, y)));
    }
    let (re, im) = parts(z);
    if z.is_exact() {
        let Some((x, y)) = gaussian::sqrt(&rational(&re), &rational(&im)) else {
            return Ok(None);
        };
        let (x, y) = gaussian::pow(&x, &y, p)?;
        return Ok(Some(from_parts(Number::from(x), Number::from(y))));
    }
    let precision = if matches!(z.0, Repr::MachineComplex(_)) {
        Precision::Machine
    } else {
        precision(&re, &im)
    };
    let (x, y) = real::complex_half_pow(&exact(&re), &exact(&im), p, precision)?;
    Ok(Some(from_parts(Number::from(x), Number::from(y))))
}

// --- Machine formulas --------------------------------------------------------

/// `(re + im I)^n` by repeated squaring with the machine product; `None` on
/// overflow or underflow, or for `|n|` beyond `u64`.
fn machine_pow(re: f64, im: f64, n: &Integer) -> Option<(f64, f64)> {
    let k = n.abs().to_u64()?;
    let mut result: Option<(f64, f64)> = None;
    let mut base = (re, im);
    let bits = u64::BITS - k.leading_zeros();
    for i in 0..bits {
        if k >> i & 1 == 1 {
            result = Some(match result {
                None => base,
                Some((x, y)) => machine_mul(x, y, base.0, base.1)?,
            });
        }
        if i + 1 < bits {
            base = machine_mul(base.0, base.1, base.0, base.1)?;
        }
    }
    let (x, y) = result?;
    if n.is_negative() {
        machine_div(1.0, 0.0, x, y)
    } else {
        Some((x, y))
    }
}

/// `2^k` for `|k| <= 1022`, exactly.
fn pow2(k: i32) -> f64 {
    debug_assert!((-1022..=1022).contains(&k));
    f64::from_bits(((k + 1023) as u64) << 52)
}

/// `(a, b) 2^(-2j)` and `j`, with the larger part scaled to `[1, 4)`, so that
/// squares neither overflow nor underflow. `a` and `b` are not both 0.
fn scaled(a: f64, b: f64) -> (f64, f64, i32) {
    let m = a.abs().max(b.abs());
    let e = ((m.to_bits() >> 52) & 0x7ff) as i32 - 1023; // m is normal
    let j = e.div_euclid(2);
    let s = pow2(-2 * j);
    (a * s, b * s, j)
}

/// `|a + b I|`, from IEEE operations only (the platform's `hypot` may round
/// differently from one system to another); `None` out of range.
pub(in crate::number) fn machine_abs(a: f64, b: f64) -> Option<f64> {
    if a == 0.0 && b == 0.0 {
        return Some(0.0);
    }
    let (a, b, j) = scaled(a, b);
    let h = a.mul_add(a, b * b).sqrt() * pow2(j) * pow2(j);
    valid(h).then_some(h)
}

/// The principal square root of `a + b I` by the formula without
/// cancellation: with `t = sqrt((|z| + |a|) / 2)`, it is `t + b/(2t) I` for
/// `a >= 0` and `|b|/(2t) + sign(b) t I` for `a < 0`; `None` out of range.
fn machine_sqrt(a: f64, b: f64) -> Option<(f64, f64)> {
    if a == 0.0 && b == 0.0 {
        return Some((0.0, 0.0));
    }
    let (sa, sb, j) = scaled(a, b);
    let abs = sa.mul_add(sa, sb * sb).sqrt();
    // sqrt of the scaled number is the root times 2^-j.
    let t = ((abs + sa.abs()) * 0.5).sqrt() * pow2(j);
    let (x, y) = if a >= 0.0 {
        (t, b / (2.0 * t))
    } else {
        (b.abs() / (2.0 * t), t.copysign(b))
    };
    (valid(x) && valid(y)).then_some((x, y))
}
