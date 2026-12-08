// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Correctly rounded scaling by a power of a base, `x * B^k`: the core of
//! reading reals from text and writing them as text.
//!
//! The backend's own base conversion is not used: for large exponents it
//! estimates `B^k` through logarithms without an error bound, so its last
//! bit is not guaranteed.
//!
//! When `B^k` is cheap to compute exactly, it is. Otherwise the value is
//! enclosed between a lower and an upper bound at a working precision `w`;
//! if both bounds give the same result, so does the value, because every
//! rule below is monotone. If not, `w` doubles, and once it reaches the cost
//! of the exact computation, the exact computation runs. A value very close
//! to a rounding boundary therefore costs more, but the result is always
//! exact. Ties (a value exactly on a boundary) only occur when the exact
//! computation is cheap.

use dashu_int::ops::{BitTest, DivRem, UnsignedAbs};
use dashu_int::{IBig, UBig};

use super::{Mid, round, round_op};
use crate::error::NumError;

/// The cost, in bits, below which `x * B^k` is computed exactly at once.
/// Callers outside tests pass this; tests pass 0 (always try the bounds
/// first) or `u128::MAX` (always exact) to compare the two paths.
pub(super) const EXACT_LIMIT: u128 = 1 << 16;

/// A positive number `sig * 2^exp`.
#[derive(Clone, Debug)]
pub(super) struct Dyadic {
    pub sig: UBig,
    pub exp: i128,
}

impl Dyadic {
    /// `|mid|`, which must be nonzero.
    pub fn abs_of(mid: &Mid) -> Dyadic {
        Dyadic {
            sig: mid.significand().clone().unsigned_abs(),
            exp: mid.exponent() as i128,
        }
    }

    /// The position just above the leading bit: `self < 2^lead`.
    pub fn lead(&self) -> i128 {
        self.exp + self.sig.bit_len() as i128
    }
}

/// How an integer result is rounded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum IntRule {
    /// Toward zero (the values are positive).
    Floor,
    /// To the nearest integer, ties to even.
    Nearest,
}

/// `x * base^k`, correctly rounded to `bits` significant bits, ties to even.
///
/// # Errors
///
/// [`NumError::Overflow`] or [`NumError::Underflow`] if the result lies
/// beyond the exponent range of big reals.
pub(super) fn to_bits(
    x: &Dyadic,
    base: u32,
    k: i128,
    bits: u32,
    limit: u128,
) -> Result<Mid, NumError> {
    let exact = |num: UBig, num_exp: i128, den: UBig| {
        let exp = isize::try_from(num_exp).map_err(|_| out_of_range(num_exp))?;
        let num = Mid::new(IBig::from(num), exp);
        if den == UBig::ONE {
            Ok(round(num, bits))
        } else {
            let den = Mid::new(IBig::from(den), 0);
            round_op(bits, |ctx| ctx.div(&num, &den))
        }
    };
    drive(
        x,
        base,
        k,
        u128::from(bits),
        limit,
        |sig, exp| round_dyadic(sig, exp, bits),
        exact,
    )
}

/// `x * base^k` rounded to an integer by `rule`. `bits` is a guess of the
/// result's size, used only to pick the first working precision.
pub(super) fn to_int(
    x: &Dyadic,
    base: u32,
    k: i128,
    rule: IntRule,
    bits: u128,
    limit: u128,
) -> UBig {
    let exact = |num: UBig, num_exp: i128, den: UBig| {
        let shift = usize::try_from(num_exp.unsigned_abs()).expect("exact path is cheap");
        if num_exp >= 0 {
            int_round(&(num << shift), &den, rule)
        } else {
            int_round(&num, &(den << shift), rule)
        }
    };
    drive(
        x,
        base,
        k,
        bits,
        limit,
        |sig, exp| dyadic_to_int(sig, exp, rule),
        exact,
    )
}

/// Runs `approx` on bounds of `x * base^k` until both bounds agree, or
/// `exact` on `num * 2^num_exp / den` = `x * base^k`.
fn drive<T: PartialEq>(
    x: &Dyadic,
    base: u32,
    k: i128,
    target_bits: u128,
    limit: u128,
    approx: impl Fn(&UBig, i128) -> T,
    exact: impl FnOnce(UBig, i128, UBig) -> T,
) -> T {
    // A power of two only moves the exponent.
    if base.is_power_of_two() {
        return approx(&x.sig, x.exp + k * i128::from(base.trailing_zeros()));
    }
    let n = k.unsigned_abs();
    let cost = n
        .saturating_mul(u128::from(u32::BITS - (base - 1).leading_zeros()))
        .saturating_add(x.sig.bit_len() as u128)
        .saturating_add(x.exp.unsigned_abs());
    if cost > limit {
        let mut w = target_bits + u128::from(bit_len(n)) + 64;
        while w < cost {
            let w_usize = usize::try_from(w).expect("working precision fits in memory");
            let (lo, hi, exp) = bounds(x, base, n, k < 0, w_usize);
            let result = approx(&lo, exp);
            if result == approx(&hi, exp) {
                return result;
            }
            w *= 2;
        }
    }
    let n = usize::try_from(n).expect("exact path is cheap");
    let power = UBig::from(base).pow(n);
    if k >= 0 {
        exact(&x.sig * power, x.exp, UBig::ONE)
    } else {
        exact(x.sig.clone(), x.exp, power)
    }
}

/// Bounds `lo * 2^exp <= x * base^(±n) <= hi * 2^exp` (the power is
/// negative if `negative`), with `hi / lo` about `1 + 2^-(w - bit_len(n))`.
fn bounds(x: &Dyadic, base: u32, n: u128, negative: bool, w: usize) -> (UBig, UBig, i128) {
    let (p, p_exp, t) = power_below(base, n, w);
    // base^n lies in [P, P * (1 + 2^-t)], where P = p * 2^p_exp.
    if negative {
        // x / base^n lies in [x / (P (1 + 2^-t)), x / P], and
        // x / (P (1 + 2^-t)) >= (x / P) (1 - 2^-t).
        let z = (w + p.bit_len() + 2).saturating_sub(x.sig.bit_len());
        let q = (&x.sig << z) / &p; // q * 2^exp <= x / P < (q + 1) * 2^exp
        let exp = x.exp - p_exp - z as i128;
        let cut = (&q >> t) + UBig::ONE;
        let lo = if q > cut { &q - cut } else { UBig::ZERO };
        (lo, q + UBig::ONE, exp)
    } else {
        let lo = &x.sig * p;
        let hi = &lo + (&lo >> t) + UBig::ONE; // >= lo * (1 + 2^-t)
        (lo, hi, x.exp + p_exp)
    }
}

/// `(p, e, t)` with `p * 2^e <= base^n <= p * 2^e * (1 + 2^-t)` and `p` at
/// most `w` bits.
///
/// Binary powering, truncating to `w` bits after every step. A truncation
/// shrinks the value by a factor of at least `1 - 2^(1-w)`, and the factor
/// from step `j` (of `L = bit_len(n)`) is later squared `L - j` times, so the
/// total shrinking is at least `(1 - 2^(1-w))^(2^L)`. For `w >= L + 4` that
/// is within `1 + 2^(L+3-w)` of 1.
fn power_below(base: u32, n: u128, w: usize) -> (UBig, i128, usize) {
    let steps = bit_len(n) as usize;
    debug_assert!(w >= steps + 8);
    let mut p = UBig::ONE;
    let mut e: i128 = 0;
    for i in (0..steps).rev() {
        p = &p * &p;
        e *= 2;
        if n >> i & 1 == 1 {
            p *= UBig::from(base);
        }
        let len = p.bit_len();
        if len > w {
            p >>= len - w;
            e += (len - w) as i128;
        }
    }
    (p, e, w - steps - 3)
}

/// `sig * 2^exp` rounded to `bits` significant bits, ties to even.
fn round_dyadic(sig: &UBig, exp: i128, bits: u32) -> Result<Mid, NumError> {
    if *sig == UBig::ZERO {
        return Ok(Mid::zero());
    }
    let (mut m, mut e) = (sig.clone(), exp);
    let len = m.bit_len();
    let bits = bits as usize;
    if len > bits {
        let shift = len - bits;
        let q = &m >> shift;
        let rem = &m - (&q << shift);
        let half = UBig::ONE << (shift - 1);
        let up = rem > half || (rem == half && q.bit(0));
        m = if up { q + UBig::ONE } else { q };
        e += shift as i128;
    }
    // Normalize before the range check: trailing zeros raise the exponent.
    let tz = m.trailing_zeros().expect("nonzero");
    m >>= tz;
    e += tz as i128;
    let e = isize::try_from(e).map_err(|_| out_of_range(e))?;
    Ok(Mid::new(IBig::from(m), e))
}

/// `sig * 2^exp` rounded to an integer by `rule`.
fn dyadic_to_int(sig: &UBig, exp: i128, rule: IntRule) -> UBig {
    if exp >= 0 {
        return sig << usize::try_from(exp).expect("integer result fits in memory");
    }
    let shift = exp.unsigned_abs();
    if shift > sig.bit_len() as u128 {
        // sig * 2^exp < 2^(bit_len - shift) <= 1/2: both rules give 0.
        return UBig::ZERO;
    }
    int_round(sig, &(UBig::ONE << shift as usize), rule)
}

/// `num / den` rounded to an integer by `rule`.
fn int_round(num: &UBig, den: &UBig, rule: IntRule) -> UBig {
    let (q, r) = num.div_rem(den);
    match rule {
        IntRule::Floor => q,
        IntRule::Nearest => {
            let twice = r << 1;
            if twice > *den || (twice == *den && q.bit(0)) {
                q + UBig::ONE
            } else {
                q
            }
        }
    }
}

/// The error for a binary exponent `e` outside the range of big reals.
fn out_of_range(e: i128) -> NumError {
    if e > 0 {
        NumError::Overflow
    } else {
        NumError::Underflow
    }
}

/// The number of bits of `n`: 0 for 0.
fn bit_len(n: u128) -> u32 {
    u128::BITS - n.leading_zeros()
}
