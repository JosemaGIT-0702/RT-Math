// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exact Gaussian rationals `a + b I`: integer powers and principal square
//! roots, for complex numbers with exact parts and for the exact paths of
//! complex numbers with big-real parts (RFC 0001, "Complex numbers").

use dashu_int::IBig;

use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;

/// `(re + im I)^n`, exactly.
///
/// # Errors
///
/// - [`NumError::Indeterminate`] for `0^0`, [`NumError::DivisionByZero`] for
///   a negative power of 0.
/// - [`NumError::Overflow`] if the result could not fit in memory: an
///   exponent beyond `usize` for a base other than 0 and the units
///   `±1`, `±I`.
pub(crate) fn pow(
    re: &Rational,
    im: &Rational,
    n: &Integer,
) -> Result<(Rational, Rational), NumError> {
    let raw = pow_raw(re, im, n)?;
    let den = Integer::from_ibig(raw.den);
    let part =
        |v: IBig| Rational::new(Integer::from_ibig(v), den.clone()).expect("positive denominator");
    Ok((part(raw.re), part(raw.im)))
}

/// A Gaussian rational `(re + im I) / den` with `den > 0`, not reduced.
pub(crate) struct Raw {
    pub re: IBig,
    pub im: IBig,
    pub den: IBig,
}

/// [`pow`] without reducing the result to lowest terms, which costs more
/// than the power itself when only a rounding of it is needed.
///
/// # Errors
///
/// As for [`pow`].
pub(crate) fn pow_raw(re: &Rational, im: &Rational, n: &Integer) -> Result<Raw, NumError> {
    let zero = re.is_zero() && im.is_zero();
    NumError::check_power(zero, n.signum().cmp(&0))?;
    // re + im I = (a + b I) / d with integers a, b and d > 0.
    let (rd, id) = (
        re.denom().ibig().into_owned(),
        im.denom().ibig().into_owned(),
    );
    let g = Integer::from_ibig(rd.clone())
        .gcd(&Integer::from_ibig(id.clone()))
        .ibig()
        .into_owned();
    let d = &rd / &g * &id;
    let a = re.numer().ibig().into_owned() * (&d / &rd);
    let b = im.numer().ibig().into_owned() * (&d / &id);
    if n.is_zero() {
        return Ok(Raw {
            re: IBig::ONE,
            im: IBig::ZERO,
            den: IBig::ONE,
        });
    }
    if zero {
        return Ok(Raw {
            re: a,
            im: b,
            den: d,
        });
    }
    // The units ±1, ±I: u^4 == 1, so u^n == u^(n mod 4).
    let unit = d == IBig::ONE && (a.clone() * &a + b.clone() * &b) == IBig::ONE;
    let k = if unit {
        let r = n.ibig().as_ref() % IBig::from(4);
        usize::try_from(&((r + IBig::from(4)) % IBig::from(4))).expect("0..4")
    } else {
        // |a + b I| / d != 1, so the result grows with |n| and needs |n| to
        // fit in memory.
        n.abs()
            .to_u64()
            .and_then(|k| usize::try_from(k).ok())
            .ok_or(NumError::Overflow)?
    };
    // A negative power: 1/(a + b I) = d (a - b I) / (a^2 + b^2). For a unit
    // the reduced exponent n mod 4 is already positive.
    let (x, y, den) = if n.is_negative() && !unit {
        let norm = &a * &a + &b * &b;
        (&d * a, -(&d * b), norm)
    } else {
        (a, b, d)
    };
    let (p, q) = power(x, y, k);
    Ok(Raw {
        re: p,
        im: q,
        den: den.pow(k),
    })
}

/// The principal square root of `re + im I` if it is itself a Gaussian
/// rational: `sqrt(-4) == 2 I`, `sqrt(3 + 4 I) == 2 + I`; `None` for
/// `sqrt(2)` or `sqrt(I)`.
pub(crate) fn sqrt(re: &Rational, im: &Rational) -> Option<(Rational, Rational)> {
    let zero = Rational::from(Integer::ZERO);
    if im.is_zero() {
        return if re.is_negative() {
            Some((zero, rational_sqrt(&-re)?))
        } else {
            Some((rational_sqrt(re)?, zero))
        };
    }
    // sqrt(re + im I) = x + y I with x = sqrt((|z| + re)/2) > 0 (im != 0
    // makes |z| > |re|) and y = im / (2 x).
    let abs = rational_sqrt(&(&(re * re) + &(im * im)))?;
    let two = Rational::from(Integer::from(2));
    let x = rational_sqrt(&(&abs + re).checked_div(&two).expect("2 != 0"))?;
    let y = im.checked_div(&(&two * &x)).expect("x > 0");
    Some((x, y))
}

/// The principal `q`-th root of `re + im I`, for `im != 0`, if it is
/// itself a Gaussian rational: `(2 + 11 I)^(1/3) == 2 + I`,
/// `(-7 + 24 I)^(1/4) == 2 + I`; `None` for `(1 + I)^(1/2)` or
/// `(-2 - 11 I)^(1/3)`, whose Gaussian cube root `-2 - I` is not the
/// principal one.
///
/// The root is found near an approximation of the principal root by
/// Newton steps in Gaussian integers, then checked exactly: the other
/// `q`-th roots are too far from the approximation to be found instead.
pub(crate) fn root(re: &Rational, im: &Rational, q: usize) -> Option<(Rational, Rational)> {
    debug_assert!(!im.is_zero() && q >= 2);
    if q == 2 {
        return sqrt(re, im);
    }
    // The norm of a q-th power is a q-th power: most bases stop here.
    let norm = &(re * re) + &(im * im);
    norm.numer().root_exact(q)?;
    norm.denom().root_exact(q)?;
    // re + im I = (a + b I) / d, and its root is the root of the Gaussian
    // integer (a + b I) d^(q-1), divided by d.
    let (rd, id) = (
        re.denom().ibig().into_owned(),
        im.denom().ibig().into_owned(),
    );
    let g = Integer::from_ibig(rd.clone())
        .gcd(&Integer::from_ibig(id.clone()))
        .ibig()
        .into_owned();
    let d = &rd / &g * &id;
    let scale = d.pow(q - 1);
    let a = re.numer().ibig().into_owned() * (&d / &rd) * &scale;
    let b = im.numer().ibig().into_owned() * (&d / &id) * &scale;
    let (x, y) = integer_root(&a, &b, q)?;
    let d = Integer::from_ibig(d);
    let part = |v: IBig| Rational::new(Integer::from_ibig(v), d.clone()).expect("d > 0");
    Some((part(x), part(y)))
}

/// The principal `q`-th root of the Gaussian integer `a + b I` if it is a
/// Gaussian integer.
fn integer_root(a: &IBig, b: &IBig, q: usize) -> Option<(IBig, IBig)> {
    use dashu_int::ops::BitTest;
    // The principal root in polar form, from the leading 60 bits of a and b:
    // its argument arg(a + b I) / q, its size |a + b I|^(1/q) as a power
    // of 2.
    let bits = a.bit_len().max(b.bit_len());
    let shift = bits.saturating_sub(60);
    let top = |v: &IBig| i64::try_from(&(v >> shift)).expect("60 bits") as f64;
    let (af, bf) = (top(a), top(b));
    let angle = bf.atan2(af) / q as f64;
    let size = (af.hypot(bf).log2() + shift as f64) / q as f64;
    // Within the precision of an f64 when the root fits one; else a start
    // for Newton's method, scaled by 2^k.
    let k = (size.floor() as i64 - 48).max(0);
    let scale = (size - k as f64).exp2();
    let start = |c: f64| IBig::from((scale * c).round() as i64) << (k as usize);
    let mut v = (start(angle.cos()), start(angle.sin()));
    if k > 0 {
        v = newton(a, b, q, v)?;
    }
    (power(v.0.clone(), v.1.clone(), q) == (a.clone(), b.clone())).then_some(v)
}

/// Newton's method for `v^q == a + b I` from `v`, in Gaussian integers:
/// `v ← ((q - 1) v^q + a + b I) / (q v^(q-1))`, rounded, until it stops
/// moving.
fn newton(a: &IBig, b: &IBig, q: usize, mut v: (IBig, IBig)) -> Option<(IBig, IBig)> {
    let q_big = IBig::from(q);
    for _ in 0..128 {
        let (pr, pi) = power(v.0.clone(), v.1.clone(), q - 1);
        let (vr, vi) = (&pr * &v.0 - &pi * &v.1, &pr * &v.1 + &pi * &v.0);
        let nr = (&q_big - IBig::ONE) * vr + a;
        let ni = (&q_big - IBig::ONE) * vi + b;
        let (dr, di) = (&q_big * pr, &q_big * pi);
        let norm = &dr * &dr + &di * &di;
        if norm == IBig::ZERO {
            return None;
        }
        // (nr + ni I) / (dr + di I), each part rounded to the nearest.
        let next = (
            round_div(&nr * &dr + &ni * &di, &norm),
            round_div(&ni * &dr - &nr * &di, &norm),
        );
        if next == v {
            return Some(v);
        }
        v = next;
    }
    Some(v)
}

/// `x / n` rounded to the nearest integer, for `n > 0`.
fn round_div(x: IBig, n: &IBig) -> IBig {
    use dashu_int::ops::DivEuclid;
    let twice: IBig = n * IBig::from(2u8);
    let shifted: IBig = x * IBig::from(2u8) + n;
    shifted.div_euclid(twice)
}

/// The square root of `r >= 0` if it is rational.
fn rational_sqrt(r: &Rational) -> Option<Rational> {
    let (p, q) = (r.numer().root_exact(2)?, r.denom().root_exact(2)?);
    Some(Rational::new(p, q).expect("positive denominator"))
}

/// `(x + y I)^k` for Gaussian integers, by repeated squaring.
fn power(x: IBig, y: IBig, mut k: usize) -> (IBig, IBig) {
    let mul = |(a, b): &(IBig, IBig), (c, d): &(IBig, IBig)| (a * c - b * d, a * d + b * c);
    let mut result = (IBig::ONE, IBig::ZERO);
    let mut base = (x, y);
    while k > 0 {
        if k & 1 == 1 {
            result = mul(&result, &base);
        }
        k >>= 1;
        if k > 0 {
            base = mul(&base, &base);
        }
    }
    result
}
