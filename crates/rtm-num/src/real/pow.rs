// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Powers of reals with exact exponents: `x^n` and `x^(p/q)`.

use dashu_int::ops::{BitTest, UnsignedAbs};
use dashu_int::{IBig, UBig};

use super::scale::{self, Dyadic, EXACT_LIMIT, Power};
use super::{Mid, Real, exact_mid, negated, with_precision};
use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;

/// The largest radicand, in bits, for a root that has no exact value: a
/// `q`-th root at working precision `w` takes the integer root of a number
/// of about `q * w` bits. Beyond it [`Real::pow`] gives no result.
const ROOT_LIMIT: usize = 1 << 28;

impl Real {
    /// `self` raised to an exact power, correctly rounded at the precision
    /// of `self` (machine reals stay machine reals): `2.^(1/2)` is
    /// `1.4142135623730951`, `1.5^3` is `3.375`.
    ///
    /// - `Ok(Some(x))`: the power. `x^0` is 1 at the precision of `x`.
    /// - `Ok(None)`: no real result here. Fractional powers of negative
    ///   numbers are complex, as in Mathematica (`(-8.)^(1/3)` is
    ///   `1.+1.732 I`). Roots of very high degree, whose radicand would pass
    ///   2^28 bits, wait for the elementary functions of Phase 3.
    ///
    /// The precision does not drop, unlike Mathematica's significance
    /// arithmetic (``N[2,30]^3`` has 29.5 digits there, 30 here); the error
    /// bounds of Phase 3 will track it instead.
    ///
    /// # Errors
    ///
    /// - [`NumError::Indeterminate`] for `0.^0`.
    /// - [`NumError::DivisionByZero`] for a negative power of 0.
    /// - [`NumError::Overflow`] or [`NumError::Underflow`] if a big result
    ///   lies beyond the exponent range of big reals.
    pub fn pow(&self, exp: &Rational) -> Result<Option<Real>, NumError> {
        NumError::check_power(self.is_zero(), exp.signum().cmp(&0))?;
        let precision = self.precision();
        if exp.is_zero() {
            return Ok(Some(Real::from_integer(&Integer::ONE, precision)));
        }
        if self.is_zero() {
            return Ok(Some(self.clone())); // exp > 0
        }
        let (p, q) = (exp.numer(), exp.denom());
        if self.is_negative() && !q.is_one() {
            return Ok(None); // the principal root is complex
        }
        let base = Dyadic::abs_of(&exact_mid(self));
        let n = (&*p.ibig()).unsigned_abs();
        let bits = precision.bits();
        let magnitude = if q.is_one() {
            integer_power(base, n, p.is_negative(), bits)?
        } else {
            let Some(q) = q.to_u64().and_then(|q| usize::try_from(q).ok()) else {
                return Ok(None);
            };
            match exact_root(&base, q) {
                Some(root) => integer_power(root, n, p.is_negative(), bits)?,
                None => match inexact_root(base, n, p.is_negative(), q, bits)? {
                    Some(m) => m,
                    None => return Ok(None),
                },
            }
        };
        // Only integer powers of negative numbers get here.
        let negative = self.is_negative() && p.is_odd();
        let mid = if negative {
            negated(&magnitude)
        } else {
            magnitude
        };
        Ok(Some(with_precision(mid, precision)))
    }
}

/// `base^(±n)`, correctly rounded to `bits`.
fn integer_power(base: Dyadic, n: UBig, negative: bool, bits: u32) -> Result<Mid, NumError> {
    let one = Dyadic {
        sig: UBig::ONE,
        exp: 0,
    };
    let power = Power { base, n, negative };
    scale::to_bits(&one, &power, bits, EXACT_LIMIT)
}

/// The `q`-th root of `base` if it is a binary floating-point number.
/// `base`'s significand is odd, so that happens exactly when `q` divides its
/// exponent and its significand is a perfect `q`-th power.
fn exact_root(base: &Dyadic, q: usize) -> Option<Dyadic> {
    let q_wide = i128::try_from(q).ok()?;
    if base.exp % q_wide != 0 {
        return None;
    }
    let sig = Integer::from_ibig(IBig::from(base.sig.clone())).root_exact(q)?;
    Some(Dyadic {
        sig: (&*sig.ibig()).unsigned_abs(),
        exp: base.exp / q_wide,
    })
}

/// `base^(±n/q)` for a base that has no exact `q`-th root, correctly rounded
/// to `bits`; `None` past [`ROOT_LIMIT`].
///
/// The root is irrational, so it is never on a rounding boundary: bounds of
/// `base^(±n)` at growing working precision, and then the integer `q`-th
/// roots of those bounds, eventually round alike.
fn inexact_root(
    base: Dyadic,
    n: UBig,
    negative: bool,
    q: usize,
    bits: u32,
) -> Result<Option<Mid>, NumError> {
    let one = Dyadic {
        sig: UBig::ONE,
        exp: 0,
    };
    let power = Power { base, n, negative };
    let mut w = bits as usize + power.n.bit_len() + q.ilog2() as usize + 64;
    loop {
        if q.saturating_mul(w + 2) > ROOT_LIMIT {
            return Ok(None);
        }
        let Some((lo, hi, exp)) = scale::bounds(&one, &power, w) else {
            // base^(±n) is beyond 2^(±2^119), so its root is beyond
            // 2^(±2^119 / q): out of range.
            return Err(if power.grows() {
                NumError::Overflow
            } else {
                NumError::Underflow
            });
        };
        // The root lies in [r_lo 2^lo_exp, (r_hi + 1) 2^hi_exp).
        let (r_lo, lo_exp) = root_floor(&lo, exp, q, w);
        let (r_hi, hi_exp) = root_floor(&hi, exp, q, w);
        let below = scale::round_dyadic(&r_lo, lo_exp, bits);
        if below == scale::round_dyadic(&(r_hi + UBig::ONE), hi_exp, bits) {
            return below.map(Some);
        }
        w *= 2;
    }
}

/// `(r, e)` with `r * 2^e <= (s * 2^exp)^(1/q) < (r + 1) * 2^e` and `r` of
/// at least `w` bits.
fn root_floor(s: &UBig, exp: i128, q: usize, w: usize) -> (UBig, i128) {
    let q_wide = q as i128;
    // Shift s left by z so that it has about q (w + 1) bits and exp - z is
    // a multiple of q.
    let z0 = (q * (w + 1)).saturating_sub(s.bit_len()) as i128;
    let z = z0 + (exp - z0).rem_euclid(q_wide);
    let r = (s << z as usize).nth_root(q);
    (r, (exp - z) / q_wide)
}
