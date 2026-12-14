// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Correctly rounded powers `z^n` and `z^(p/2)` of complex numbers with
//! big-real parts: each part of the result is the exact value rounded once
//! (RFC 0001, "Complex numbers").
//!
//! The parts are computed in [`Approx`] enclosures at a working precision
//! that doubles until both parts can be rounded (Ziv's strategy). That only
//! fails to end when a part is exactly 0 or exactly halfway between two
//! representable values:
//!
//! - A part of `z^n` (`z = a + b I`, `a` and `b` rational and nonzero) is 0
//!   only if `|a| == |b|`: `z^n` real or imaginary means `z / conj(z)` is a
//!   root of unity in `Q(I)`, one of `±1`, `±I`. That case, and `a` or `b`
//!   being 0, have closed forms and are handled first.
//! - A part of `z^(p/2)` (`p` odd, `b != 0`) is never 0 for the same
//!   reason, since its square `z^p` would then be real. It is irrational
//!   unless `sqrt(z)` is a Gaussian rational, which the exact path finds.
//! - Halfway cases need the exact value. It is computed when it is cheap,
//!   and otherwise once the working precision has grown to its cost.

use dashu_int::ops::{BitTest, UnsignedAbs};
use dashu_int::{IBig, UBig};

use super::approx::Approx;
use super::sums::Exact;
use super::{Mid, Precision, Real, lead, mid_signum, negated, round_op, with_precision};
use crate::error::NumError;
use crate::gaussian;
use crate::integer::Integer;

/// The cost, in bits, below which an integer power of a complex number is
/// computed exactly at once. Lower than for reals (`scale::EXACT_LIMIT`):
/// an exact complex power costs several big products and a long division
/// per part, while the enclosures usually decide at the first working
/// precision. Half powers always try the enclosures first: their exact
/// value is rarely a Gaussian rational, so an exact attempt is mostly
/// wasted.
const EXACT_LIMIT: u128 = 1 << 12;

/// `(a + b I)^n` with each part correctly rounded to `precision`. `n` is
/// not 0, and `a + b I` is not 0 if `n < 0`.
///
/// # Errors
///
/// [`NumError::Overflow`] or [`NumError::Underflow`] if a part is beyond the
/// exponent range of big reals.
pub(crate) fn pow(
    a: &Exact,
    b: &Exact,
    n: &Integer,
    precision: Precision,
) -> Result<(Real, Real), NumError> {
    pow_with_limit(a, b, n, precision, EXACT_LIMIT)
}

/// [`pow`], computing exactly at once below `limit` bits of cost (tests
/// pass 0 to exercise the enclosures).
fn pow_with_limit(
    a: &Exact,
    b: &Exact,
    n: &Integer,
    precision: Precision,
    limit: u128,
) -> Result<(Real, Real), NumError> {
    let bits = precision.bits();
    let n = n.ibig().into_owned();
    let (re, im) = match (a.is_zero(), b.is_zero()) {
        (true, true) => (Mid::zero(), Mid::zero()), // n > 0
        (true, false) => rotate(real_pow(b, &n, bits, limit)?, &n),
        (false, true) => (real_pow(a, &n, bits, limit)?, Mid::zero()),
        _ if a.abs_eq(b) => diagonal(a, b, &n, bits, limit)?,
        _ => ziv(&Base { a, b, half: false }, &n, bits, limit)?,
    };
    Ok((with_precision(re, precision), with_precision(im, precision)))
}

/// `(a + b I)^(p/2)` (the principal value) for odd `p`, with each part
/// correctly rounded to `precision`. `b` is not 0, or `a` is negative.
///
/// # Errors
///
/// As for [`pow`].
pub(crate) fn half_pow(
    a: &Exact,
    b: &Exact,
    p: &Integer,
    precision: Precision,
) -> Result<(Real, Real), NumError> {
    half_pow_with_limit(a, b, p, precision, 0)
}

/// [`half_pow`] with the exact-cost limit of [`pow_with_limit`].
fn half_pow_with_limit(
    a: &Exact,
    b: &Exact,
    p: &Integer,
    precision: Precision,
    limit: u128,
) -> Result<(Real, Real), NumError> {
    let bits = precision.bits();
    if a.is_zero() && b.is_zero() {
        let zero = with_precision(Mid::zero(), precision); // p > 0
        return Ok((zero.clone(), zero));
    }
    let p = p.ibig().into_owned();
    let (re, im) = ziv(&Base { a, b, half: true }, &p, bits, limit)?;
    Ok((with_precision(re, precision), with_precision(im, precision)))
}

/// `x^n` for real `x != 0`, correctly rounded to `bits`.
fn real_pow(x: &Exact, n: &IBig, bits: u32, limit: u128) -> Result<Mid, NumError> {
    let zero = Exact::integer(&Integer::ZERO);
    Ok(ziv(
        &Base {
            a: x,
            b: &zero,
            half: false,
        },
        n,
        bits,
        limit,
    )?
    .0)
}

/// `(m I)^n` from `m^n`: the unit `I^n` rotates it.
fn rotate(m: Mid, n: &IBig) -> (Mid, Mid) {
    match quarter(n) {
        0 => (m, Mid::zero()),
        1 => (Mid::zero(), m),
        2 => (negated(&m), Mid::zero()),
        _ => (Mid::zero(), negated(&m)),
    }
}

/// `n mod 4`.
fn quarter(n: &IBig) -> u8 {
    let r = n % IBig::from(4);
    u8::try_from(&((r + IBig::from(4)) % IBig::from(4))).expect("0..4")
}

/// `(a + b I)^n` for `|a| == |b| != 0`: with `a + b I = a (1 + s I)`,
/// `s = ±1`, and `(1 + s I)^2 = 2 s I`, the power is
/// `a^n 2^k (s I)^k (1 + s I)^r` for `n = 2 k + r`, `r` in `{0, 1}`.
fn diagonal(
    a: &Exact,
    b: &Exact,
    n: &IBig,
    bits: u32,
    limit: u128,
) -> Result<(Mid, Mid), NumError> {
    let s = if a.signum() == b.signum() { 1 } else { -1 };
    let two = IBig::from(2);
    let r = ((n % &two) + &two) % &two;
    let k = (n - &r) / &two;
    let m = real_pow(a, n, bits, limit)?;
    let k_shift = isize::try_from(&k).map_err(|_| {
        if k > IBig::ZERO {
            NumError::Overflow
        } else {
            NumError::Underflow
        }
    })?;
    let e = m.exponent().checked_add(k_shift).ok_or(if k_shift > 0 {
        NumError::Overflow
    } else {
        NumError::Underflow
    })?;
    let m = Mid::new(m.significand().clone(), e);
    // (s I)^k = s^k I^k.
    let m = if s < 0 && (&k % &two) != IBig::ZERO {
        negated(&m)
    } else {
        m
    };
    let (re, im) = rotate(m, &k);
    if r == IBig::ZERO {
        return Ok((re, im));
    }
    // (re + im I)(1 + s I) with one of re, im zero.
    Ok(if mid_signum(&im) == 0 {
        let im = if s < 0 { negated(&re) } else { re.clone() };
        (re, im)
    } else {
        let re = if s < 0 { im.clone() } else { negated(&im) };
        (re, im)
    })
}

// --- Ziv's strategy ----------------------------------------------------------

/// The base of a power: `a + b I`, or its square root if `half`.
struct Base<'a> {
    a: &'a Exact,
    b: &'a Exact,
    half: bool,
}

/// `base^n`, correctly rounded to `bits`.
fn ziv(base: &Base<'_>, n: &IBig, bits: u32, limit: u128) -> Result<(Mid, Mid), NumError> {
    let k = n.unsigned_abs();
    let cost = exact_cost(base, &k);
    let mut tried_exact = false;
    if cost <= limit {
        tried_exact = true;
        if let Some(result) = exact(base, n, bits)? {
            return Ok(result);
        }
    }
    // Repeated squaring doubles the relative error per step, so the error
    // grows like |n|: start with that many extra bits.
    let mut wp = bits.saturating_add(2 * bit_len(&k)).saturating_add(32);
    loop {
        if let Some(result) = attempt(base, *n < IBig::ZERO, &k, bits, wp)? {
            return Ok(result);
        }
        if !tried_exact && u128::from(wp) >= cost {
            tried_exact = true;
            if let Some(result) = exact(base, n, bits)? {
                return Ok(result);
            }
        }
        wp = wp.checked_mul(2).ok_or(NumError::Overflow)?;
    }
}

fn bit_len(k: &UBig) -> u32 {
    u32::try_from(k.bit_len()).unwrap_or(u32::MAX)
}

/// One enclosure of `base^n` at `wp` bits; `None` if it does not decide
/// the rounding.
fn attempt(
    base: &Base<'_>,
    negative: bool,
    k: &UBig,
    bits: u32,
    wp: u32,
) -> Result<Option<(Mid, Mid)>, NumError> {
    let mut z = (Approx::of(base.a, wp)?, Approx::of(base.b, wp)?);
    if base.half {
        let Some(root) = sqrt(&z, base.a.signum(), base.b.signum(), wp)? else {
            return Ok(None);
        };
        z = root;
    }
    if negative {
        let Some(inverse) = recip(&z, wp)? else {
            return Ok(None);
        };
        z = inverse;
    }
    let w = power(z, k, wp)?;
    match (w.0.round(bits)?, w.1.round(bits)?) {
        (Some(re), Some(im)) => Ok(Some((re, im))),
        _ => Ok(None),
    }
}

type Pair = (Approx, Approx);

fn mul(x: &Pair, y: &Pair, wp: u32) -> Result<Pair, NumError> {
    let (a, b) = x;
    let (c, d) = y;
    let re = a.mul(c, wp)?.add(&b.mul(d, wp)?.neg(), wp)?;
    let im = a.mul(d, wp)?.add(&b.mul(c, wp)?, wp)?;
    Ok((re, im))
}

/// `z^k` by repeated squaring.
fn power(z: Pair, k: &UBig, wp: u32) -> Result<Pair, NumError> {
    let mut result: Option<Pair> = None;
    let mut base = z;
    let bits = k.bit_len();
    for i in 0..bits {
        if k.bit(i) {
            result = Some(match result {
                None => base.clone(),
                Some(r) => mul(&r, &base, wp)?,
            });
        }
        if i + 1 < bits {
            base = mul(&base, &base, wp)?;
        }
    }
    Ok(result.expect("k > 0"))
}

/// `1 / z = (a - b I) / (a^2 + b^2)`; `None` if the enclosure may hold 0.
fn recip((a, b): &Pair, wp: u32) -> Result<Option<Pair>, NumError> {
    let norm = a.mul(a, wp)?.add(&b.mul(b, wp)?, wp)?;
    let (Some(re), Some(im)) = (a.div(&norm, wp)?, b.neg().div(&norm, wp)?) else {
        return Ok(None);
    };
    Ok(Some((re, im)))
}

/// The principal square root of `a + b I`, by the formula without
/// cancellation: with `t = sqrt((|z| + |a|) / 2)`, it is `t + b/(2t) I`
/// for `a >= 0` and `|b|/(2t) + sign(b) t I` for `a < 0`. `sa` and `sb` are
/// the exact signs of `a` and `b`.
fn sqrt((a, b): &Pair, sa: i32, sb: i32, wp: u32) -> Result<Option<Pair>, NumError> {
    let norm = a.mul(a, wp)?.add(&b.mul(b, wp)?, wp)?;
    let Some(abs) = norm.sqrt(wp)? else {
        return Ok(None);
    };
    let abs_a = if sa < 0 { a.neg() } else { a.clone() };
    let Some(t) = abs.add(&abs_a, wp)?.scale(-1)?.sqrt(wp)? else {
        return Ok(None);
    };
    let two_t = t.scale(1)?;
    let abs_b = if sb < 0 { b.neg() } else { b.clone() };
    Ok(if sa >= 0 {
        b.div(&two_t, wp)?.map(|y| (t, y))
    } else {
        let y = if sb < 0 { t.neg() } else { t.clone() };
        abs_b.div(&two_t, wp)?.map(|x| (x, y))
    })
}

// --- The exact path ----------------------------------------------------------

/// An estimate, in bits, of the size of the exact `base^n`.
fn exact_cost(base: &Base<'_>, k: &UBig) -> u128 {
    let (a, b) = (base.a, base.b);
    let parts = [a, b].into_iter().filter(|e| !e.is_zero());
    let top = parts.clone().map(|e| lead(&e.m)).max().unwrap_or(0);
    let bottom = parts
        .clone()
        .map(|e| e.m.exponent() as i128)
        .min()
        .unwrap_or(0);
    let denominators: u128 = parts.map(|e| e.q.bit_len() as u128).sum();
    let size = (top - bottom).unsigned_abs() + denominators + 2;
    let k = u128::try_from(k).unwrap_or(u128::MAX);
    let factor = if base.half { k.saturating_add(4) } else { k };
    size.saturating_mul(factor)
}

/// `base^n` from the exact value, rounded once; `None` if the base is a
/// square root that is not a Gaussian rational (then the parts are
/// irrational and the enclosures decide).
fn exact(base: &Base<'_>, n: &IBig, bits: u32) -> Result<Option<(Mid, Mid)>, NumError> {
    let (mut re, mut im) = (base.a.to_rational(), base.b.to_rational());
    if base.half {
        let Some(root) = gaussian::sqrt(&re, &im) else {
            return Ok(None);
        };
        (re, im) = root;
    }
    let raw = gaussian::pow_raw(&re, &im, &Integer::from_ibig(n.clone()))?;
    Ok(Some((
        rounded(raw.re, &raw.den, bits)?,
        rounded(raw.im, &raw.den, bits)?,
    )))
}

/// `num / den` (`den > 0`, the fraction not necessarily reduced),
/// correctly rounded to `precision`.
///
/// # Errors
///
/// As for [`pow`].
#[cfg(test)]
pub(crate) fn ratio_rounded(num: IBig, den: &IBig, precision: Precision) -> Result<Real, NumError> {
    Ok(with_precision(
        rounded(num, den, precision.bits())?,
        precision,
    ))
}

/// `num / den` correctly rounded to `bits`.
fn rounded(num: IBig, den: &IBig, bits: u32) -> Result<Mid, NumError> {
    if num == IBig::ZERO {
        return Ok(Mid::zero());
    }
    let num = Mid::new(num, 0);
    let den = Mid::new(den.clone(), 0);
    round_op(bits, |ctx| ctx.div(&num, &den))
}

#[cfg(test)]
mod tests;
