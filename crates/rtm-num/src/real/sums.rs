// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Correctly rounded sums of products, quotients of such sums, and square
//! roots of sums of squares: the parts of complex products, quotients and
//! absolute values (RFC 0001, "Complex numbers").
//!
//! The operands are exact values: integers, fractions and the exact values
//! of reals. Each result is the exact value rounded once. Two terms of very
//! different size would make the exact sum huge (`2^(2^40) + 1/3`); then
//! the smaller term is reduced to what can still change the rounding, its
//! sign, as [`sum_rounded`] does for plain sums.

use dashu_int::ops::{BitTest, SquareRootRem, UnsignedAbs};
use dashu_int::{IBig, UBig};

use super::{
    Mid, Precision, Real, exact_mid, lead, mid_signum, negated, round, round_op, sum_rounded,
    with_precision,
};
use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;

/// An exact value `m / q`: a binary floating-point numerator and a positive
/// integer denominator. Every integer, fraction and real is one.
#[derive(Clone, Debug)]
pub(crate) struct Exact {
    pub(super) m: Mid,
    pub(super) q: UBig,
}

impl Exact {
    /// The integer `n`.
    pub(crate) fn integer(n: &Integer) -> Exact {
        Exact {
            m: Mid::new(n.ibig().into_owned(), 0),
            q: UBig::ONE,
        }
    }

    /// The fraction `r`.
    pub(crate) fn rational(r: &Rational) -> Exact {
        Exact {
            m: Mid::new(r.numer().ibig().into_owned(), 0),
            q: r.denom().ibig().into_owned().unsigned_abs(),
        }
    }

    /// The exact value of `x`.
    pub(crate) fn real(x: &Real) -> Exact {
        Exact {
            m: exact_mid(x),
            q: UBig::ONE,
        }
    }

    /// Is this 0?
    pub(crate) fn is_zero(&self) -> bool {
        mid_signum(&self.m) == 0
    }

    /// -1, 0 or 1, according to the sign.
    pub(crate) fn signum(&self) -> i32 {
        mid_signum(&self.m)
    }

    /// `|self| == |other|`?
    pub(crate) fn abs_eq(&self, other: &Exact) -> bool {
        // |m1| q2 == |m2| q1, compared by size first.
        let (x, y) = (scale(&self.m, &other.q), scale(&other.m, &self.q));
        lead(&x) == lead(&y)
            && x.significand().unsigned_abs() == y.significand().unsigned_abs()
            && x.exponent() == y.exponent()
    }

    /// The value as a fraction. Large for values far from 1, such as
    /// `2^(2^40)`: only for exact paths whose cost was checked.
    pub(crate) fn to_rational(&self) -> Rational {
        let sig = Integer::from_ibig(self.m.significand().clone());
        let q = Integer::from_ibig(IBig::from(self.q.clone()));
        let e = self.m.exponent();
        let two = Integer::from_ibig(IBig::ONE << e.unsigned_abs());
        let (num, den) = if e >= 0 {
            (&sig * &two, q)
        } else {
            (sig, &q * &two)
        };
        Rational::new(num, den).expect("q > 0")
    }

    /// `-self`.
    pub(crate) fn neg(&self) -> Exact {
        Exact {
            m: Mid::new(-self.m.significand().clone(), self.m.exponent()),
            q: self.q.clone(),
        }
    }

    /// `self * other`, exactly.
    ///
    /// # Errors
    ///
    /// [`NumError::Overflow`] or [`NumError::Underflow`] if the exponent
    /// leaves the range of big reals.
    pub(crate) fn mul(&self, other: &Exact) -> Result<Exact, NumError> {
        Ok(Exact {
            m: mul_mid(&self.m, &other.m)?,
            q: &self.q * &other.q,
        })
    }
}

/// `(n[0] + n[1]) / (d[0] + d[1])`, correctly rounded to `precision`.
/// The denominator must not be 0. A sum of products is the case
/// `d == [1, 0]`.
///
/// # Errors
///
/// [`NumError::Overflow`] or [`NumError::Underflow`] if the result or an
/// intermediate product lies beyond the exponent range of big reals.
pub(crate) fn ratio(
    n: [&Exact; 2],
    d: [&Exact; 2],
    precision: Precision,
) -> Result<Real, NumError> {
    // Clear the denominators: (a/p + b/q) / (c/r + e/s)
    //   = ((a q + b p) r s) / ((c s + e r) p q), every term binary.
    let (qn, qd) = (&n[0].q * &n[1].q, &d[0].q * &d[1].q);
    let a = scale(&n[0].m, &(&n[1].q * &qd));
    let b = scale(&n[1].m, &(&n[0].q * &qd));
    let c = scale(&d[0].m, &(&d[1].q * &qn));
    let e = scale(&d[1].m, &(&d[0].q * &qn));
    let mid = quotient_of_sums([a, b], [c, e], precision.bits())?;
    Ok(with_precision(mid, precision))
}

/// `sqrt(a^2 + b^2)`, correctly rounded to `precision`.
///
/// # Errors
///
/// As for [`ratio`].
pub(crate) fn hypot(a: &Exact, b: &Exact, precision: Precision) -> Result<Real, NumError> {
    // sqrt(x^2/p^2 + y^2/q^2) = sqrt(x^2 q^2 + y^2 p^2) / (p q).
    let q = &a.q * &b.q;
    let x = scale(&mul_mid(&a.m, &a.m)?, &(&b.q * &b.q));
    let y = scale(&mul_mid(&b.m, &b.m)?, &(&a.q * &a.q));
    let q2 = &q * &q;
    let bits = precision.bits();
    let (big, small) = by_size(x, y);
    let mid = if mid_signum(&small) == 0 {
        sqrt_rounded(&big, &q2, bits)?
    } else {
        sqrt_plus_tiny(&big, &small, &q, &q2, bits)?
    };
    Ok(with_precision(mid, precision))
}

/// The significand size, in bits, from which [`complex_product`] uses three
/// big products instead of four: below it the extra sums cost about what
/// the saved product does.
const GAUSS_BITS: i128 = 1 << 9;

/// The parts of `(a + b I) (c + d I)` with three big products instead of
/// four (Gauss): `a c - b d` and `(a + b) (c + d) - a c - b d`, from the
/// same exact values as the textbook formula and correctly rounded to
/// `precision`. `None` where it does not apply or does not pay: a part
/// that is 0 or not binary (a fraction), significands below `GAUSS_BITS`,
/// or parts so far apart that `a + b` or `c + d` would be much larger
/// than the parts themselves.
pub(crate) fn complex_product(
    x: [&Exact; 4],
    precision: Precision,
) -> Option<Result<(Real, Real), NumError>> {
    if x.iter().any(|e| e.is_zero() || e.q != UBig::ONE) {
        return None;
    }
    let sizes = x.map(|e| bit_len(e.m.significand()));
    if sizes.iter().min()? < &GAUSS_BITS {
        return None;
    }
    // `x + y` exactly, if it is not much longer than the longer of the two.
    let sum = |x: &Mid, y: &Mid, size: i128| {
        let span = lead(x).max(lead(y)) - (x.exponent().min(y.exponent()) as i128);
        (span <= 2 * size).then(|| exact_sum(x, y))
    };
    let [a, b, c, d] = x.map(|e| &e.m);
    let s = sum(a, b, sizes[0].max(sizes[1]))?;
    let t = sum(c, d, sizes[2].max(sizes[3]))?;
    Some((|| {
        let ac = mul_mid(a, c)?;
        let bd = mul_mid(b, d)?;
        let st = mul_mid(&s, &t)?;
        let one = || [Mid::new(IBig::ONE, 0), Mid::zero()];
        let bits = precision.bits();
        let im = quotient_of_sums([st, negated(&exact_sum(&ac, &bd))], one(), bits)?;
        let re = quotient_of_sums([ac, negated(&bd)], one(), bits)?;
        Ok((with_precision(re, precision), with_precision(im, precision)))
    })())
}

// --- Quotients of sums -----------------------------------------------------

/// `(n[0] + n[1]) / (d[0] + d[1])` for binary values, correctly rounded to
/// `bits`.
fn quotient_of_sums(n: [Mid; 2], d: [Mid; 2], bits: u32) -> Result<Mid, NumError> {
    let [a, b] = n;
    let [c, e] = d;
    let (a, b) = by_size(a, b);
    let (c, e) = by_size(c, e);
    let (gap_n, gap_m) = (gap(&a, &b), gap(&c, &e));
    // A sum is split into its larger term and a tiny rest when the rest is
    // so far below that only its sign can matter. How far is far enough
    // depends on the size of the other sum's exact form, so the decision is
    // revisited until it is stable; each round makes a split sum exact, so
    // there are at most three rounds, and every exact sum stays small.
    let sizes = [&a, &b, &c, &e].map(|m| bit_len(m.significand()));
    let first = 2 * i128::from(bits) + 4 * sizes.iter().max().copied().unwrap_or(0) + 64;
    let (mut split_n, mut split_m) = (gap_n >= first, gap_m >= first);
    loop {
        let n0 = if split_n {
            a.clone()
        } else {
            exact_sum(&a, &b)
        };
        let m0 = if split_m {
            c.clone()
        } else {
            exact_sum(&c, &e)
        };
        let needed =
            i128::from(bits) + 2 * bit_len(m0.significand()) + bit_len(n0.significand()) + 16;
        let fix_n = split_n && gap_n < needed;
        let fix_m = split_m && gap_m < needed;
        if fix_n || fix_m {
            split_n &= !fix_n;
            split_m &= !fix_m;
            continue;
        }
        let zero = Mid::zero();
        let tiny_n = if split_n { &b } else { &zero };
        let tiny_m = if split_m { &e } else { &zero };
        if let Some(mid) = quotient_plus_tiny(&n0, &m0, tiny_n, tiny_m, bits)? {
            return Ok(mid);
        }
        // Not reached when the thresholds above hold; kept as a safe path.
        return quotient_rounded(&exact_sum(&a, &b), &exact_sum(&c, &e), bits);
    }
}

/// `(n0 + b) / (m0 + e)` with `b`, `e` tiny next to `n0`, `m0` (or 0).
/// `None` if the tiny terms are not small enough to round by sign alone.
fn quotient_plus_tiny(
    n0: &Mid,
    m0: &Mid,
    b: &Mid,
    e: &Mid,
    bits: u32,
) -> Result<Option<Mid>, NumError> {
    if mid_signum(n0) == 0 {
        // Only an exact sum can be 0, and then b is 0 too.
        return Ok(Some(Mid::zero()));
    }
    // v - n0/m0 = (b m0 - e n0) / (m0 (m0 + e)). The denominator is
    // positive (|e| < |m0|/2), so the difference has the sign of
    // delta = b m0 - e n0, and is below 2^(lead(delta) - 2 lead(m0) + 3).
    let p1 = mul_mid(b, m0)?;
    let p2 = mul_mid(e, n0)?;
    let Some((sign, delta_lead)) = difference_sign(&p1, &p2) else {
        return quotient_rounded(n0, m0, bits).map(Some); // v == n0/m0
    };
    let limit = delta_lead - 2 * lead(m0) + 3;
    // n0/m0 = R/o with R binary and o odd.
    let (r, o) = binary_over_odd(n0, m0)?;
    Ok(rational_plus_tiny(&r, &o, sign, limit, bits))
}

/// The rounding to `bits` of `r/o + t`, where `o` is odd, `t` has the sign
/// `sign` and `|t| < 2^limit`. `None` if `t` could still change it.
fn rational_plus_tiny(r: &Mid, o: &UBig, sign: i32, limit: i128, bits: u32) -> Option<Mid> {
    let o_len = bit_len_u(o);
    // Every rounding point near r/o (representable values and midpoints,
    // also one binade below) is a multiple of 2^g.
    let g = lead(r) - o_len - i128::from(bits) - 3;
    let sig = r.significand();
    if *o == UBig::ONE || (sig % IBig::from(o.clone())) == IBig::ZERO {
        // r/o is binary: only the sign of t matters once |t| < 2^g and r/o
        // is a multiple of 2^g, exactly as in `sum_rounded`.
        let x = Mid::new(sig / IBig::from(o.clone()), r.exponent());
        let g = (x.exponent() as i128).min(g);
        if limit > g {
            return None;
        }
        // Any stand-in of the same sign below 2^g rounds the same way.
        let stand_in = Mid::new(IBig::from(sign), isize::try_from(g - 1).ok()?);
        return sum_rounded(&x, &stand_in, bits).ok();
    }
    // r/o is not binary, so it lies at least 2^G / o from every multiple of
    // 2^G (G = min(exponent of r, g)): r/o - k 2^G = 2^G (sig 2^(e - G) - k o)
    // / o, with a nonzero integer in the brackets because o is odd and does
    // not divide sig. A smaller t cannot move it across a rounding point.
    let big_g = (r.exponent() as i128).min(g);
    if limit > big_g - o_len {
        return None;
    }
    quotient_rounded(r, &Mid::new(IBig::from(o.clone()), 0), bits).ok()
}

/// `n / m` as `R / o` with `R` binary and `o` odd and positive.
///
/// # Errors
///
/// [`NumError::Overflow`] or [`NumError::Underflow`] if `R`'s exponent is
/// beyond the range of big reals.
fn binary_over_odd(n: &Mid, m: &Mid) -> Result<(Mid, UBig), NumError> {
    let s = m.significand();
    let negative = *s < IBig::ZERO;
    let abs = s.unsigned_abs();
    let t = abs.trailing_zeros().expect("nonzero");
    let o = abs >> t;
    let sig = if negative {
        -n.significand().clone()
    } else {
        n.significand().clone()
    };
    let e = n.exponent() as i128 - m.exponent() as i128 - t as i128;
    let e = isize::try_from(e).map_err(|_| {
        if e > 0 {
            NumError::Overflow
        } else {
            NumError::Underflow
        }
    })?;
    Ok((Mid::new(sig, e), o))
}

/// The sign and a bound `L` (`|x - y| < 2^L`) of `x - y`; `None` if 0.
fn difference_sign(x: &Mid, y: &Mid) -> Option<(i32, i128)> {
    let (sx, sy) = (mid_signum(x), mid_signum(y));
    match (sx, sy) {
        (0, 0) => None,
        (_, 0) => Some((sx, lead(x))),
        (0, _) => Some((-sy, lead(y))),
        _ if lead(x) > lead(y) + 1 => Some((sx, lead(x) + 1)),
        _ if lead(y) > lead(x) + 1 => Some((-sy, lead(y) + 1)),
        _ => {
            // Leads within 1: the exact difference is small.
            let d = exact_sum(x, &Mid::new(-y.significand().clone(), y.exponent()));
            (mid_signum(&d) != 0).then(|| (mid_signum(&d), lead(&d)))
        }
    }
}

/// `n / m`, correctly rounded to `bits`.
fn quotient_rounded(n: &Mid, m: &Mid, bits: u32) -> Result<Mid, NumError> {
    if mid_signum(n) == 0 {
        return Ok(Mid::zero());
    }
    round_op(bits, |ctx| ctx.div(n, m))
}

// --- Square roots ----------------------------------------------------------

/// `sqrt((x + y) / q^2)` with `x > y > 0` and `y` maybe tiny next to `x`,
/// correctly rounded to `bits`. `x` is the square of a binary value times
/// an integer (as [`hypot`] makes it), so `sqrt(x)` is binary.
fn sqrt_plus_tiny(x: &Mid, y: &Mid, q: &UBig, q2: &UBig, bits: u32) -> Result<Mid, NumError> {
    let q_len = bit_len_u(q);
    let threshold = 2 * i128::from(bits) + 3 * q_len + bit_len(x.significand()) + 16;
    let (sx, ex) = (x.significand().unsigned_abs(), x.exponent() as i128);
    let (root, rem) = sx.sqrt_rem();
    if gap(x, y) >= threshold && rem == UBig::ZERO && ex % 2 == 0 {
        // sqrt(x + y) = sqrt(x) + t with 0 < t <= y / (2 sqrt(x)), so the
        // result is r + t/q with r = sqrt(x)/q, a fraction, and
        // 0 < t/q < 2^limit.
        let limit = lead(y) - (lead(x) + 1).div_euclid(2) - q_len + 1;
        let t = q.trailing_zeros().expect("q > 0");
        let r = Mid::new(IBig::from(root), (ex / 2 - t as i128) as isize);
        if let Some(mid) = rational_plus_tiny(&r, &(q.clone() >> t), 1, limit, bits) {
            return Ok(mid);
        }
    }
    sqrt_rounded(&exact_sum(x, y), q2, bits)
}

/// `sqrt(x / q2)` for `x >= 0`, correctly rounded to `bits`.
pub(super) fn sqrt_rounded(x: &Mid, q2: &UBig, bits: u32) -> Result<Mid, NumError> {
    if mid_signum(x) == 0 {
        return Ok(Mid::zero());
    }
    // Scale by 4^k so that the integer root has at least bits + 2 bits:
    // root = floor(sqrt(x 4^k / q2)), and a sticky bit records whether
    // anything was cut off (the square root of a remainder never lands on a
    // midpoint unless it is exact).
    let want = 2 * (i128::from(bits) + 3);
    let k = (want - lead(x) + bit_len_u(q2) + 1).div_euclid(2) + 1;
    let shift = x.exponent() as i128 + 2 * k;
    let sx = x.significand().unsigned_abs();
    let (n, inexact) = if shift >= 0 {
        let num = sx << shift as usize;
        (&num / q2, &num % q2 != UBig::ZERO)
    } else {
        let den = q2 << (-shift) as usize;
        (&sx / &den, &sx % &den != UBig::ZERO)
    };
    let (root, rem) = n.sqrt_rem();
    let sticky = inexact || rem != UBig::ZERO;
    let sig = (IBig::from(root) << 1) + IBig::from(u8::from(sticky));
    let e = isize::try_from(-k - 1).map_err(|_| NumError::Underflow)?;
    Ok(round(Mid::new(sig, e), bits))
}

// --- Helpers ---------------------------------------------------------------

/// `x * y`, exactly.
pub(super) fn mul_mid(x: &Mid, y: &Mid) -> Result<Mid, NumError> {
    if mid_signum(x) == 0 || mid_signum(y) == 0 {
        return Ok(Mid::zero());
    }
    let e = x
        .exponent()
        .checked_add(y.exponent())
        .ok_or(if x.exponent() > 0 {
            NumError::Overflow
        } else {
            NumError::Underflow
        })?;
    Ok(Mid::new(x.significand() * y.significand(), e))
}

/// `m * q`, exactly.
fn scale(m: &Mid, q: &UBig) -> Mid {
    Mid::new(m.significand() * IBig::from(q.clone()), m.exponent())
}

/// `x + y`, exactly. Only for terms of comparable size: the result has
/// about `max lead - min exponent` bits.
fn exact_sum(x: &Mid, y: &Mid) -> Mid {
    if mid_signum(x) == 0 {
        return y.clone();
    }
    if mid_signum(y) == 0 {
        return x.clone();
    }
    let e = x.exponent().min(y.exponent());
    let aligned = |m: &Mid| m.significand() << (m.exponent() - e) as usize;
    Mid::new(aligned(x) + aligned(y), e)
}

/// The two terms, larger (by leading bit) first; a zero is always smaller.
fn by_size(x: Mid, y: Mid) -> (Mid, Mid) {
    if mid_signum(&y) == 0 || (mid_signum(&x) != 0 && lead(&x) >= lead(&y)) {
        (x, y)
    } else {
        (y, x)
    }
}

/// How far `y` lies below `x` (larger first), in bits; unbounded if `y` is 0.
fn gap(x: &Mid, y: &Mid) -> i128 {
    if mid_signum(y) == 0 || mid_signum(x) == 0 {
        i128::MAX
    } else {
        lead(x) - lead(y)
    }
}

/// The bit length of `|n|`, from its words, without copying it.
fn bit_len(n: &IBig) -> i128 {
    let (_, words) = n.as_sign_words();
    words.last().map_or(0, |top| {
        words.len() as i128 * i128::from(dashu_int::Word::BITS) - i128::from(top.leading_zeros())
    })
}

fn bit_len_u(n: &UBig) -> i128 {
    n.bit_len() as i128
}
