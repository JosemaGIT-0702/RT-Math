// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Correctly rounded scaling by a power, `x * a^n` for a positive dyadic
//! `a`: the core of reading and writing reals as text (`a` = 10), and of
//! powers of reals.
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

use dashu_int::ops::{BitTest, DivRem, PowerOfTwo, UnsignedAbs};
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

/// A power `base^n` or `base^-n` of a positive dyadic base.
#[derive(Clone, Debug)]
pub(super) struct Power {
    pub base: Dyadic,
    pub n: UBig,
    /// `base^-n` instead of `base^n`.
    pub negative: bool,
}

impl Power {
    /// `base^k` for a small integer base, as in `10^k`.
    pub fn int(base: u32, k: i128) -> Power {
        Power {
            base: Dyadic {
                sig: UBig::from(base),
                exp: 0,
            },
            n: UBig::from(k.unsigned_abs()),
            negative: k < 0,
        }
    }

    /// Is the power greater than 1? (Only asked when it is not 1.)
    pub fn grows(&self) -> bool {
        let base = &self.base;
        let above_one = base.lead() > 1 || (base.lead() == 1 && !base.sig.is_power_of_two());
        above_one != self.negative
    }
}

/// `x * power`, correctly rounded to `bits` significant bits, ties to even.
///
/// # Errors
///
/// [`NumError::Overflow`] or [`NumError::Underflow`] if the result lies
/// beyond the exponent range of big reals.
pub(super) fn to_bits(x: &Dyadic, power: &Power, bits: u32, limit: u128) -> Result<Mid, NumError> {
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
    let beyond = |grows| {
        Err(if grows {
            NumError::Overflow
        } else {
            NumError::Underflow
        })
    };
    drive(
        x,
        power,
        u128::from(bits),
        limit,
        |sig, exp| round_dyadic(sig, exp, bits),
        exact,
        beyond,
    )
}

/// `x * power` rounded to an integer by `rule`. `bits` is a guess of the
/// result's size, used only to pick the first working precision. The result
/// must be small enough to exist.
pub(super) fn to_int(x: &Dyadic, power: &Power, rule: IntRule, bits: u128, limit: u128) -> UBig {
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
        power,
        bits,
        limit,
        |sig, exp| dyadic_to_int(sig, exp, rule),
        exact,
        |_| unreachable!("integer results are in range"),
    )
}

/// Runs `approx` on bounds of `x * power` until both bounds agree, or
/// `exact` on `num * 2^num_exp / den` = `x * power`. Calls `beyond(grows)`
/// when the power is too far out of range to track its exponent at all.
fn drive<T: PartialEq>(
    x: &Dyadic,
    power: &Power,
    target_bits: u128,
    limit: u128,
    approx: impl Fn(&UBig, i128) -> T,
    exact: impl FnOnce(UBig, i128, UBig) -> T,
    beyond: impl FnOnce(bool) -> T,
) -> T {
    let Power { base, n, negative } = power;
    // A power of two only moves the exponent.
    if base.sig == UBig::ONE {
        let shift = i128::try_from(n)
            .ok()
            .and_then(|n| n.checked_mul(base.exp))
            .map(|s| if *negative { -s } else { s })
            .and_then(|s| x.exp.checked_add(s));
        return match shift {
            Some(exp) => approx(&x.sig, exp),
            None => beyond(power.grows()),
        };
    }
    let n_wide = u128::try_from(n).unwrap_or(u128::MAX);
    let cost = n_wide
        .saturating_mul(base.sig.bit_len() as u128 + base.exp.unsigned_abs())
        .saturating_add(x.sig.bit_len() as u128)
        .saturating_add(x.exp.unsigned_abs());
    if cost > limit {
        let mut w = target_bits + n.bit_len() as u128 + 64;
        while w < cost {
            let w_usize = usize::try_from(w).expect("working precision fits in memory");
            let Some((lo, hi, exp)) = bounds(x, power, w_usize) else {
                return beyond(power.grows());
            };
            let result = approx(&lo, exp);
            if result == approx(&hi, exp) {
                return result;
            }
            w *= 2;
        }
    }
    let n_usize = usize::try_from(n).expect("exact path is cheap");
    let Some(p_exp) = i128::try_from(n_usize)
        .ok()
        .and_then(|n| n.checked_mul(base.exp))
    else {
        return beyond(power.grows());
    };
    let p = base.sig.pow(n_usize);
    if *negative {
        exact(x.sig.clone(), x.exp - p_exp, p)
    } else {
        exact(&x.sig * p, x.exp + p_exp, UBig::ONE)
    }
}

/// Bounds `lo * 2^exp <= x * power <= hi * 2^exp`, with `hi / lo` about
/// `1 + 2^-(w - bit_len(n))`. `None` if the power lies so far out of range
/// that its exponent cannot be tracked.
pub(super) fn bounds(x: &Dyadic, power: &Power, w: usize) -> Option<(UBig, UBig, i128)> {
    let (p, p_exp, t) = power_below(&power.base, &power.n, w)?;
    // base^n lies in [P, P * (1 + 2^-t)], where P = p * 2^p_exp.
    Some(if power.negative {
        // x / base^n lies in [x / (P (1 + 2^-t)), x / P], and
        // x / (P (1 + 2^-t)) >= (x / P) (1 - 2^-t).
        let z = (w + p.bit_len() + 2).saturating_sub(x.sig.bit_len());
        let q = (&x.sig << z) / &p; // q * 2^exp <= x / P < (q + 1) * 2^exp
        let exp = x.exp - p_exp - z as i128;
        let cut = (&q >> t) + UBig::ONE;
        let lo = if q > cut { &q - cut } else { UBig::ZERO };
        (lo, q + UBig::ONE, exp)
    } else {
        // At least w bits, so that one unit in the last place is small.
        let lo = &x.sig * p;
        let z = (w + 2).saturating_sub(lo.bit_len());
        let lo = lo << z;
        let hi = &lo + (&lo >> t) + UBig::ONE; // >= lo * (1 + 2^-t)
        (lo, hi, x.exp + p_exp - z as i128)
    })
}

/// `(p, e, t)` with `p * 2^e <= base^n <= p * 2^e * (1 + 2^-t)` and `p` at
/// most `w` bits. `None` once `|e|` passes `2^120`: then `base^n` is beyond
/// `2^(±2^119)`, since every partial power lies between 1 and `base^n`.
///
/// Binary powering, truncating to `w` bits after every step. A truncation
/// shrinks the value by a factor of at least `1 - 2^(1-w)`, and the factor
/// from step `j` (of `L = bit_len(n)`) is later squared `L - j` times, so the
/// total shrinking is at least `(1 - 2^(1-w))^(2^L)`. For `w >= L + 4` that
/// is within `1 + 2^(L+3-w)` of 1.
fn power_below(base: &Dyadic, n: &UBig, w: usize) -> Option<(UBig, i128, usize)> {
    let steps = n.bit_len();
    debug_assert!(w >= steps + 8);
    let mut p = UBig::ONE;
    let mut e: i128 = 0;
    for i in (0..steps).rev() {
        p = &p * &p;
        e *= 2;
        if n.bit(i) {
            p *= &base.sig;
            e += base.exp;
        }
        let len = p.bit_len();
        if len > w {
            p >>= len - w;
            e += (len - w) as i128;
        }
        if e.unsigned_abs() > 1 << 120 {
            return None;
        }
    }
    Some((p, e, w - steps - 3))
}

/// `sig * 2^exp` rounded to `bits` significant bits, ties to even.
pub(super) fn round_dyadic(sig: &UBig, exp: i128, bits: u32) -> Result<Mid, NumError> {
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
