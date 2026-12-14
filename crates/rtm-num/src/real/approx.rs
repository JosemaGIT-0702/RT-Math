// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Enclosures for computations that are refined until their result can be
//! rounded: a value at a working precision together with a rigorous bound
//! on its distance from the exact value.
//!
//! This is the machinery of Ziv's strategy, used for the correctly rounded
//! powers of complex numbers: compute an enclosure at a working precision;
//! if both ends of every enclosed part round alike, that is the correctly
//! rounded result; if not, double the working precision. The ball
//! arithmetic of Phase 3 will replace it.

use core::cmp::Ordering;

use dashu_int::{IBig, Word};

use super::sums::{Exact, mul_mid, sqrt_rounded};
use super::{Mid, lead, mid_signum, negated, round, round_op, sum_rounded};
use crate::error::NumError;

/// A value `mid` with `|exact - mid| <= err`.
#[derive(Clone, Debug)]
pub(super) struct Approx {
    mid: Mid,
    err: Bound,
}

impl Approx {
    /// An exact value.
    pub fn exact(mid: Mid) -> Approx {
        Approx {
            mid,
            err: Bound::ZERO,
        }
    }

    /// The exact value `e`, rounded to `wp` bits.
    ///
    /// # Errors
    ///
    /// [`NumError::Overflow`] or [`NumError::Underflow`] at the edges of the
    /// exponent range.
    pub fn of(e: &Exact, wp: u32) -> Result<Approx, NumError> {
        if e.q == dashu_int::UBig::ONE {
            return Ok(Approx::exact(e.m.clone()));
        }
        let q = Mid::new(IBig::from(e.q.clone()), 0);
        let mid = round_op(wp, |ctx| ctx.div(&e.m, &q))?;
        Ok(Approx::rounded(mid, wp))
    }

    /// `mid`, rounded to `wp` bits from some exact value, with the bound
    /// for that rounding: half a unit in the last place, `2^(lead - wp - 1)`,
    /// widened to `2^(lead - wp)` in case the rounding reached the next
    /// power of 2.
    fn rounded(mid: Mid, wp: u32) -> Approx {
        let err = if mid_signum(&mid) == 0 {
            Bound::ZERO
        } else {
            Bound::power_of_two(lead(&mid) - i128::from(wp))
        };
        Approx { mid, err }
    }

    /// `-self`.
    pub fn neg(&self) -> Approx {
        Approx {
            mid: negated(&self.mid),
            err: self.err,
        }
    }

    /// `self * 2^k`, exactly.
    pub fn scale(&self, k: isize) -> Result<Approx, NumError> {
        let mid = if mid_signum(&self.mid) == 0 {
            self.mid.clone()
        } else {
            let e = self.mid.exponent().checked_add(k).ok_or(if k > 0 {
                NumError::Overflow
            } else {
                NumError::Underflow
            })?;
            Mid::new(self.mid.significand().clone(), e)
        };
        Ok(Approx {
            mid,
            err: self.err.scale(k as i64),
        })
    }

    /// `self + other`, at `wp` bits.
    ///
    /// # Errors
    ///
    /// As for [`of`](Self::of).
    pub fn add(&self, other: &Approx, wp: u32) -> Result<Approx, NumError> {
        let sum = Approx::rounded(sum_rounded(&self.mid, &other.mid, wp)?, wp);
        Ok(Approx {
            err: self.err.add_up(other.err).add_up(sum.err),
            ..sum
        })
    }

    /// `self * other`, at `wp` bits.
    ///
    /// # Errors
    ///
    /// As for [`of`](Self::of).
    pub fn mul(&self, other: &Approx, wp: u32) -> Result<Approx, NumError> {
        let product = Approx::rounded(round(mul_mid(&self.mid, &other.mid)?, wp), wp);
        // |xy - XY| <= |x| eY + |Y| ex + ex eY, with x the midpoints.
        let (x, y) = (Bound::up(&self.mid), Bound::up(&other.mid));
        let (ex, ey) = (self.err, other.err);
        let err = x.mul_up(ey).add_up(y.mul_up(ex)).add_up(ex.mul_up(ey));
        Ok(Approx {
            err: err.add_up(product.err),
            ..product
        })
    }

    /// `self / other`, at `wp` bits; `None` if `other` may be 0.
    ///
    /// # Errors
    ///
    /// As for [`of`](Self::of).
    pub fn div(&self, other: &Approx, wp: u32) -> Result<Option<Approx>, NumError> {
        // |Y| >= low > 0 for every Y in other.
        let Some(low) = lower(&other.mid, other.err) else {
            return Ok(None);
        };
        let quotient = if mid_signum(&self.mid) == 0 {
            Approx::exact(Mid::zero())
        } else {
            Approx::rounded(round_op(wp, |ctx| ctx.div(&self.mid, &other.mid))?, wp)
        };
        // |x/y - X/Y| = |x (Y - y) - y (X - x)| / |y Y|
        //             <= (|x| eY + |y| eX) / (|y| low).
        let (x, y) = (Bound::up(&self.mid), Bound::up(&other.mid));
        let num = x.mul_up(other.err).add_up(y.mul_up(self.err));
        let den = Bound::down(&other.mid).mul_down(low);
        let Some(err) = num.div_up(den) else {
            return Ok(None);
        };
        Ok(Some(Approx {
            err: err.add_up(quotient.err),
            ..quotient
        }))
    }

    /// `sqrt(self)`, at `wp` bits; `None` unless `self` is certainly
    /// positive (or exactly 0).
    ///
    /// # Errors
    ///
    /// As for [`of`](Self::of).
    pub fn sqrt(&self, wp: u32) -> Result<Option<Approx>, NumError> {
        if mid_signum(&self.mid) == 0 && self.err.is_zero() {
            return Ok(Some(Approx::exact(Mid::zero())));
        }
        if mid_signum(&self.mid) < 0 {
            return Ok(None);
        }
        let Some(low) = lower(&self.mid, self.err) else {
            return Ok(None);
        };
        let root = Approx::rounded(sqrt_rounded(&self.mid, &dashu_int::UBig::ONE, wp)?, wp);
        // |sqrt(X) - sqrt(x)| = |X - x| / (sqrt(X) + sqrt(x)) <= e / (2 sqrt(low)).
        let Some(err) = self.err.div_up(low.sqrt_down().scale(1)) else {
            return Ok(None);
        };
        Ok(Some(Approx {
            err: err.add_up(root.err),
            ..root
        }))
    }

    /// The value rounded to `bits`, if every value in the enclosure rounds
    /// the same way.
    ///
    /// # Errors
    ///
    /// As for [`of`](Self::of).
    pub fn round(&self, bits: u32) -> Result<Option<Mid>, NumError> {
        if self.err.is_zero() {
            return Ok(Some(round(self.mid.clone(), bits)));
        }
        let err = self.err.to_mid();
        let low = sum_rounded(&self.mid, &negated(&err), bits)?;
        let high = sum_rounded(&self.mid, &err, bits)?;
        Ok((low == high).then_some(low))
    }
}

/// A positive lower bound of `|x| - e`, if there is one.
fn lower(x: &Mid, e: Bound) -> Option<Bound> {
    let x = Bound::down(x);
    (x.cmp(e) == Ordering::Greater)
        .then(|| x.sub_down(e))
        .filter(|d| !d.is_zero())
}

// --- Error bounds --------------------------------------------------------------

/// The significant bits of a [`Bound`].
const BOUND_BITS: u32 = 32;

/// A nonnegative bound `m 2^e`, rounded up (or down, for lower bounds) to
/// [`BOUND_BITS`] bits after every operation: `m` is 0 or has exactly
/// `BOUND_BITS` bits. Two machine words, so bounds never allocate.
///
/// Exponents saturate: bounds that far out mean that the computation is
/// out of range anyway, and the midpoints report that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bound {
    m: u64,
    e: i64,
}

/// The exponent range of bounds, well inside `i64` so that sums of two
/// exponents cannot overflow.
const EXPONENT_LIMIT: i64 = i64::MAX / 4;

impl Bound {
    const ZERO: Bound = Bound { m: 0, e: 0 };

    fn is_zero(self) -> bool {
        self.m == 0
    }

    /// `2^k`.
    fn power_of_two(k: i128) -> Bound {
        let k = k.clamp(-i128::from(EXPONENT_LIMIT), i128::from(EXPONENT_LIMIT)) as i64;
        Bound {
            m: 1 << (BOUND_BITS - 1),
            e: k - i64::from(BOUND_BITS - 1),
        }
    }

    /// `v 2^e` rounded to `BOUND_BITS` bits, up or down; `lost` says that
    /// the value lies strictly between `v 2^e` and `(v + 1) 2^e` (bits below
    /// it were dropped).
    fn new(v: u128, e: i64, lost: bool, up: bool) -> Bound {
        if v == 0 {
            debug_assert!(!lost, "a dropped tail of 0 is 0");
            return Bound::ZERO;
        }
        let len = 128 - v.leading_zeros();
        if lost && len <= BOUND_BITS {
            // v + 1 fits: round to it exactly.
            return Bound::new(if up { v + 1 } else { v }, e, false, up);
        }
        let (mut m, mut e, lost) = if len <= BOUND_BITS {
            let shift = BOUND_BITS - len;
            ((v << shift) as u64, e - i64::from(shift), lost)
        } else {
            let shift = len - BOUND_BITS;
            let tail = v & ((1u128 << shift) - 1);
            ((v >> shift) as u64, e + i64::from(shift), lost || tail != 0)
        };
        if up && lost {
            m += 1;
            if m == 1 << BOUND_BITS {
                m >>= 1;
                e += 1;
            }
        }
        Bound {
            m,
            e: e.clamp(-EXPONENT_LIMIT, EXPONENT_LIMIT),
        }
    }

    /// `|x|` rounded up or down, from the top words of its significand.
    fn of_mid(x: &Mid, up: bool) -> Bound {
        let (_, words) = x.significand().as_sign_words();
        if words.is_empty() {
            return Bound::ZERO;
        }
        let w = Word::BITS as usize;
        let k = (128 / w).min(words.len());
        let (low, top) = words.split_at(words.len() - k);
        let v = top
            .iter()
            .rev()
            .fold(0u128, |v, &word| v << w | u128::from(word));
        let lost = low.iter().any(|&word| word != 0);
        let e = (x.exponent() as i64).saturating_add((low.len() * w) as i64);
        Bound::new(v, e, lost, up)
    }

    /// An upper bound of `|x|`.
    fn up(x: &Mid) -> Bound {
        Bound::of_mid(x, true)
    }

    /// A lower bound of `|x|`.
    fn down(x: &Mid) -> Bound {
        Bound::of_mid(x, false)
    }

    /// The bound as a midpoint value, for rounding.
    fn to_mid(self) -> Mid {
        let e = isize::try_from(self.e).unwrap_or(if self.e > 0 {
            isize::MAX / 2
        } else {
            isize::MIN / 2
        });
        Mid::new(IBig::from(self.m), e)
    }

    /// `self 2^k`, exactly.
    fn scale(self, k: i64) -> Bound {
        if self.is_zero() {
            return self;
        }
        Bound {
            e: self
                .e
                .saturating_add(k)
                .clamp(-EXPONENT_LIMIT, EXPONENT_LIMIT),
            ..self
        }
    }

    fn cmp(self, other: Bound) -> Ordering {
        match (self.is_zero(), other.is_zero()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            // Both mantissas have BOUND_BITS bits.
            (false, false) => self.e.cmp(&other.e).then(self.m.cmp(&other.m)),
        }
    }

    /// `big` and `small` (`big.e >= small.e`) as `(B, S, lost)` with
    /// `big = B 2^(big.e - 64)`, `small = (S + δ) 2^(big.e - 64)`,
    /// `0 <= δ < 1`, and `lost` true when `δ > 0`.
    fn aligned(big: Bound, small: Bound) -> (u128, u128, bool) {
        let shift = (big.e - small.e).clamp(0, 200) as u32;
        let s = u128::from(small.m);
        let (s, lost) = if shift <= 64 {
            (s << (64 - shift), false)
        } else if shift - 64 < 64 {
            let d = shift - 64;
            (s >> d, s & ((1 << d) - 1) != 0)
        } else {
            (0, s != 0)
        };
        (u128::from(big.m) << 64, s, lost)
    }

    fn add_up(self, other: Bound) -> Bound {
        if self.is_zero() {
            return other;
        }
        if other.is_zero() {
            return self;
        }
        let (big, small) = if self.e >= other.e {
            (self, other)
        } else {
            (other, self)
        };
        let (b, s, lost) = Bound::aligned(big, small);
        Bound::new(b + s, big.e - 64, lost, true)
    }

    /// A lower bound of `self - other`, for `self > other`.
    fn sub_down(self, other: Bound) -> Bound {
        debug_assert_eq!(self.cmp(other), Ordering::Greater);
        if other.is_zero() {
            return self;
        }
        let (b, s, lost) = Bound::aligned(self, other);
        let d = b - s - u128::from(lost);
        Bound::new(d, self.e - 64, false, false)
    }

    fn product(self, other: Bound, up: bool) -> Bound {
        if self.is_zero() || other.is_zero() {
            return Bound::ZERO;
        }
        let p = u128::from(self.m) * u128::from(other.m);
        Bound::new(p, self.e + other.e, false, up)
    }

    fn mul_up(self, other: Bound) -> Bound {
        self.product(other, true)
    }

    fn mul_down(self, other: Bound) -> Bound {
        self.product(other, false)
    }

    /// An upper bound of `self / other`; `None` if `other` is 0.
    fn div_up(self, other: Bound) -> Option<Bound> {
        if other.is_zero() {
            return None;
        }
        if self.is_zero() {
            return Some(Bound::ZERO);
        }
        let n = u128::from(self.m) << 64;
        let d = u128::from(other.m);
        Some(Bound::new(n / d, self.e - other.e - 64, n % d != 0, true))
    }

    /// A lower bound of `sqrt(self)`.
    fn sqrt_down(self) -> Bound {
        if self.is_zero() {
            return self;
        }
        // m 2^s with s making the exponent even and the value about 2^95.
        let s: i64 = if (self.e - 64).rem_euclid(2) == 0 {
            64
        } else {
            63
        };
        let v = u128::from(self.m) << s;
        Bound::new(v.isqrt(), (self.e - s) / 2, false, false)
    }
}

#[cfg(test)]
mod tests;
