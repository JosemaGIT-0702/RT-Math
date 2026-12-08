// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arithmetic and comparison between a real and an exact number, for
//! [`Number`](crate::Number).
//!
//! A machine real turns the exact number into a machine real first and then
//! uses machine arithmetic, as Mathematica does (`1.5 + 1/3` adds `1.5` and
//! `0.3333333333333333`). A big real gives the exact result, correctly
//! rounded once to its own precision: an exact number has no error, so it
//! does not lower the precision.

use core::cmp::Ordering;

use dashu_int::IBig;
use dashu_int::ops::{BitTest, PowerOfTwo, UnsignedAbs};

use super::{
    Mid, Op, Precision, Real, Repr, big, binary_op, exact_mid, lead, mid_signum, negated, round,
    round_op, sum_rounded,
};
use crate::error::NumError;
use crate::rational::Rational;

/// `x op r`, or `r op x` if `!real_left`.
///
/// # Errors
///
/// As for [`Real::checked_add`] and [`Real::checked_div`].
pub(crate) fn exact_op(x: &Real, r: &Rational, op: Op, real_left: bool) -> Result<Real, NumError> {
    if let Op::Div = op {
        let (dividend, divisor) = if real_left {
            (x.is_zero(), r.is_zero())
        } else {
            (r.is_zero(), x.is_zero())
        };
        NumError::check_division(dividend, divisor)?;
    }
    let Repr::Big(b) = &x.0 else {
        let y = Real::from_rational(r, Precision::Machine);
        return if real_left {
            binary_op(x, &y, op)
        } else {
            binary_op(&y, x, op)
        };
    };
    let bits = b.bits.get();
    let (m, p, q) = (&b.mid, r.numer().ibig(), r.denom().ibig());
    let scaled = |a: &IBig| Mid::new(m.significand() * a, m.exponent()); // x * a
    let integer = |a: &IBig| Mid::new(a.clone(), 0);
    let mid = match (op, real_left) {
        (Op::Add, _) => add(m, &p, &q, bits)?,
        (Op::Sub, true) => add(m, &-&*p, &q, bits)?,
        (Op::Sub, false) => add(&negated(m), &p, &q, bits)?,
        (Op::Mul, _) => round_op(bits, |ctx| ctx.div(&scaled(&p), &integer(&q)))?,
        (Op::Div, true) => round_op(bits, |ctx| ctx.div(&scaled(&q), &integer(&p)))?,
        (Op::Div, false) => round_op(bits, |ctx| ctx.div(&integer(&p), &scaled(&q)))?,
    };
    Ok(big(mid, b.bits))
}

/// `x + p/q` (`q > 0`, in lowest terms), correctly rounded to `bits`.
fn add(x: &Mid, p: &IBig, q: &IBig, bits: u32) -> Result<Mid, NumError> {
    let fraction = || {
        round_op(bits, |ctx| {
            ctx.div(&Mid::new(p.clone(), 0), &Mid::new(q.clone(), 0))
        })
    };
    if *p == IBig::ZERO {
        return Ok(round(x.clone(), bits));
    }
    let q_abs = q.unsigned_abs();
    if q_abs.is_power_of_two() {
        // p/q is a binary floating-point number: add it as one.
        let r = Mid::new(p.clone(), -((q_abs.bit_len() - 1) as isize));
        return sum_rounded(x, &r, bits);
    }
    if mid_signum(x) == 0 {
        return fraction();
    }
    // 2^r_lo <= |p/q| < 2^r_hi.
    let (lp, lq) = (p.unsigned_abs().bit_len() as i128, q_abs.bit_len() as i128);
    let (r_lo, r_hi) = (lp - lq - 1, lp - lq + 1);
    let b = i128::from(bits);
    // p/q far below the last place of x: as in `sum_rounded`, only its sign
    // matters, since x is a multiple of 2^g and so is every point where the
    // rounding of x + y can change.
    let g = (x.exponent() as i128).min(lead(x) - b - 2);
    if r_hi <= g {
        let e = isize::try_from(g - 1).map_err(|_| NumError::Underflow)?;
        let sign = if *p < IBig::ZERO { -1 } else { 1 };
        return sum_rounded(x, &Mid::new(IBig::from(sign), e), bits);
    }
    // x far below the last place of p/q: the points where the rounding near
    // p/q can change are multiples of 2^G. p/q is not (its denominator has
    // an odd factor), and it stays at least 2^min(G, 0) / q away from all of
    // them, so a smaller x cannot move it across one.
    let big_g = r_lo - b - 2;
    if lead(x) <= big_g.min(0) - lq {
        return fraction();
    }
    // Comparable sizes: the exact sum (x q + p) / q, whose parts are now
    // bounded by the sizes of the inputs.
    let e = x.exponent() as i128;
    let s = e.min(0);
    let n = ((x.significand() * q) << (e - s) as usize) + (p << (-s) as usize);
    let s = isize::try_from(s).expect("bounded by the inputs");
    round_op(bits, |ctx| {
        ctx.div(&Mid::new(n, s), &Mid::new(q.clone(), 0))
    })
}

/// Compares the value of `x` with `r`.
pub(crate) fn cmp_exact(x: &Real, r: &Rational) -> Ordering {
    let (xs, rs) = (x.signum(), r.signum());
    if xs != rs || xs == 0 {
        return xs.cmp(&rs);
    }
    let m = exact_mid(x);
    let (p, q) = (r.numer().ibig(), r.denom().ibig());
    let q_abs = (&*q).unsigned_abs();
    if q_abs.is_power_of_two() {
        return m.cmp(&Mid::new(p.into_owned(), -((q_abs.bit_len() - 1) as isize)));
    }
    // Same sign; compare magnitudes. 2^r_lo <= |r| < 2^r_hi, and r is not a
    // binary floating-point number, so it never equals x.
    let (lp, lq) = (
        (&*p).unsigned_abs().bit_len() as i128,
        q_abs.bit_len() as i128,
    );
    let (r_lo, r_hi) = (lp - lq - 1, lp - lq + 1);
    let magnitude = if lead(&m) <= r_lo {
        Ordering::Less
    } else if lead(&m) > r_hi {
        Ordering::Greater
    } else {
        // Leads within 2 of each other: |m| 2^e q against |p| is cheap.
        let a = m.significand().unsigned_abs() * q_abs;
        let b = (&*p).unsigned_abs();
        let e = m.exponent();
        if e >= 0 {
            (a << e as usize).cmp(&b)
        } else {
            a.cmp(&(b << e.unsigned_abs()))
        }
    };
    if xs < 0 {
        magnitude.reverse()
    } else {
        magnitude
    }
}
