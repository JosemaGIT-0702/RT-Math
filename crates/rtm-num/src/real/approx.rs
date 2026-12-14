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

use dashu_int::IBig;
use dashu_int::ops::UnsignedAbs;

use super::sums::{Exact, mul_mid, sqrt_rounded};
use super::{Mid, lead, mid_signum, negated, round, round_op, sum_rounded};
use crate::error::NumError;

/// The significant bits kept by error bounds.
const BOUND_BITS: u32 = 30;

/// A value `mid` with `|exact - mid| <= err`.
#[derive(Clone, Debug)]
pub(super) struct Approx {
    mid: Mid,
    /// A nonnegative upper bound.
    err: Mid,
}

impl Approx {
    /// An exact value.
    pub fn exact(mid: Mid) -> Approx {
        Approx {
            mid,
            err: Mid::zero(),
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
            Mid::zero()
        } else {
            power_of_two(lead(&mid) - i128::from(wp))
        };
        Approx { mid, err }
    }

    /// `-self`.
    pub fn neg(&self) -> Approx {
        Approx {
            mid: negated(&self.mid),
            err: self.err.clone(),
        }
    }

    /// `self * 2^k`, exactly.
    pub fn scale(&self, k: isize) -> Result<Approx, NumError> {
        let shift = |m: &Mid| -> Result<Mid, NumError> {
            if mid_signum(m) == 0 {
                return Ok(m.clone());
            }
            let e = m.exponent().checked_add(k).ok_or(if k > 0 {
                NumError::Overflow
            } else {
                NumError::Underflow
            })?;
            Ok(Mid::new(m.significand().clone(), e))
        };
        Ok(Approx {
            mid: shift(&self.mid)?,
            err: shift(&self.err)?,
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
            err: up_add(&up_add(&self.err, &other.err), &sum.err),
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
        let (x, y) = (up(&abs(&self.mid)), up(&abs(&other.mid)));
        let (ex, ey) = (&self.err, &other.err);
        let err = up_add(&up_add(&up_mul(&x, ey), &up_mul(&y, ex)), &up_mul(ex, ey));
        Ok(Approx {
            err: up_add(&err, &product.err),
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
        let Some(low) = lower(&abs(&other.mid), &other.err) else {
            return Ok(None);
        };
        let quotient = if mid_signum(&self.mid) == 0 {
            Approx::exact(Mid::zero())
        } else {
            Approx::rounded(round_op(wp, |ctx| ctx.div(&self.mid, &other.mid))?, wp)
        };
        // |x/y - X/Y| = |x (Y - y) - y (X - x)| / |y Y|
        //             <= (|x| eY + |y| eX) / (|y| low).
        let (x, y) = (up(&abs(&self.mid)), up(&abs(&other.mid)));
        let num = up_add(&up_mul(&x, &other.err), &up_mul(&y, &self.err));
        let den = down(&mul_mid(&down(&abs(&other.mid)), &low)?);
        let err = up_div(&num, &den)?;
        Ok(Some(Approx {
            err: up_add(&err, &quotient.err),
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
        if mid_signum(&self.mid) == 0 && mid_signum(&self.err) == 0 {
            return Ok(Some(Approx::exact(Mid::zero())));
        }
        if mid_signum(&self.mid) < 0 {
            return Ok(None);
        }
        let Some(low) = lower(&self.mid, &self.err) else {
            return Ok(None);
        };
        let root = Approx::rounded(sqrt_rounded(&self.mid, &dashu_int::UBig::ONE, wp)?, wp);
        // |sqrt(X) - sqrt(x)| = |X - x| / (sqrt(X) + sqrt(x)) <= e / (2 sqrt(low)).
        let root_low = down(&sqrt_rounded(&low, &dashu_int::UBig::ONE, BOUND_BITS)?);
        let Some(den) = (mid_signum(&root_low) > 0)
            .then(|| Mid::new(root_low.significand().clone(), root_low.exponent() + 1))
        else {
            return Ok(None);
        };
        let err = up_div(&self.err, &den)?;
        Ok(Some(Approx {
            err: up_add(&err, &root.err),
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
        if mid_signum(&self.err) == 0 {
            return Ok(Some(round(self.mid.clone(), bits)));
        }
        let low = sum_rounded(&self.mid, &negated(&self.err), bits)?;
        let high = sum_rounded(&self.mid, &self.err, bits)?;
        Ok((low == high).then_some(low))
    }
}

// --- Error bounds: nonnegative, rounded up to BOUND_BITS bits --------------

/// `2^k`.
fn power_of_two(k: i128) -> Mid {
    // Bounds this far out mean the computation is out of range anyway; the
    // clamp keeps them valid (larger) instead of failing.
    let k = isize::try_from(k).unwrap_or(if k > 0 {
        isize::MAX / 2
    } else {
        isize::MIN / 2
    });
    Mid::new(IBig::ONE, k)
}

fn abs(x: &Mid) -> Mid {
    Mid::new(
        IBig::from(x.significand().clone().unsigned_abs()),
        x.exponent(),
    )
}

/// An upper bound of `x >= 0` with at most `BOUND_BITS + 1` bits.
fn up(x: &Mid) -> Mid {
    if mid_signum(x) == 0 {
        return Mid::zero();
    }
    let r = round(x.clone(), BOUND_BITS);
    add_exact(&r, &power_of_two(lead(&r) - i128::from(BOUND_BITS)))
}

/// A lower bound of `x >= 0`, possibly 0.
fn down(x: &Mid) -> Mid {
    if mid_signum(x) == 0 {
        return Mid::zero();
    }
    let r = round(x.clone(), BOUND_BITS);
    let d = add_exact(
        &r,
        &negated(&power_of_two(lead(&r) - i128::from(BOUND_BITS))),
    );
    if mid_signum(&d) > 0 { d } else { Mid::zero() }
}

/// A positive lower bound of `x - e` (`x, e >= 0`), if there is one.
fn lower(x: &Mid, e: &Mid) -> Option<Mid> {
    if mid_signum(e) == 0 {
        return (mid_signum(x) > 0).then(|| x.clone());
    }
    let (x, e) = (down(x), up(e));
    if mid_signum(&x) == 0 || lead(&e) > lead(&x) {
        return None;
    }
    if lead(&e) < lead(&x) - i128::from(BOUND_BITS) - 1 {
        // e is below the margin that `down` takes off.
        return Some(down(&x));
    }
    let d = down(&add_exact(&x, &negated(&e)));
    (mid_signum(&d) > 0).then_some(d)
}

fn up_add(x: &Mid, y: &Mid) -> Mid {
    if mid_signum(x) == 0 {
        return up(y);
    }
    if mid_signum(y) == 0 {
        return up(x);
    }
    let (big, small) = if lead(x) >= lead(y) { (x, y) } else { (y, x) };
    let big = up(big);
    if lead(small) < lead(&big) - i128::from(BOUND_BITS) - 1 {
        // small < 2^(lead - BOUND_BITS - 1), less than the margin `up` added.
        return up(&big);
    }
    up(&add_exact(&big, &up(small)))
}

fn up_mul(x: &Mid, y: &Mid) -> Mid {
    // Products of bounds stay far inside the exponent range or the
    // computation has failed already; saturate rather than fail.
    mul_mid(&up(x), &up(y)).map_or_else(|_| power_of_two((isize::MAX / 2) as i128), |p| up(&p))
}

/// An upper bound of `x / y` for `x >= 0` and `y > 0`.
fn up_div(x: &Mid, y: &Mid) -> Result<Mid, NumError> {
    if mid_signum(x) == 0 {
        return Ok(Mid::zero());
    }
    Ok(up(&round_op(BOUND_BITS, |ctx| ctx.div(x, y))?))
}

/// `x + y` exactly, for values whose sizes are close (bounds).
fn add_exact(x: &Mid, y: &Mid) -> Mid {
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
