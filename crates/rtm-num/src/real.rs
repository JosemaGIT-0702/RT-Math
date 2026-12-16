// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Approximate real numbers: machine reals and big reals.
//!
//! This module is also the home of **every computation on the backend's
//! binary floating-point values**, including those of complex numbers: the
//! backend (`dashu-float`) does not appear anywhere else in the crate, so
//! that replacing it, or working around its faults, touches one module only.
//! The submodules:
//!
//! - `exact`, `pow`, `scale`, `text`: real arithmetic, powers and text.
//! - `sums`: correctly rounded sums of products, quotients of such sums and
//!   square roots of sums of squares, the parts of complex products,
//!   quotients and absolute values.
//! - `approx`: enclosures (a value and a rigorous error bound) for results
//!   refined until they can be rounded (Ziv's strategy).
//! - `cpow`: correctly rounded powers and square roots of complex numbers.
//!
//! These kernels take exact values and give finished [`Real`]s; the rules
//! of complex numbers (normal form, which parts stay exact, which precision
//! a part gets, machine formulas) live with them in `number::complex`.

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use core::num::NonZeroU32;
use core::ops::Neg;
use std::f64::consts::{LOG2_10, LOG10_2};

use dashu_float::round::mode::HalfEven;
use dashu_float::{Context, FBig, FpError};
use dashu_int::ops::{BitTest, UnsignedAbs};
use dashu_int::{IBig, Sign};

use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;

/// A binary floating-point value: `significand * 2^exponent`, exact.
type Mid = dashu_float::Repr<2>;
/// The backend's float type, used only to call its operations.
type Float = FBig<HalfEven, 2>;

/// The precision of a [`Real`].
///
/// Precision is stored in **bits**. A literal written with decimal digits,
/// such as ``1.5`30``, gets `ceil(30 * log2(10)) = 100` bits, and
/// [`digits`](Self::digits) gives back a value whose integer part is the 30
/// that was written. That round trip holds for every whole number of digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precision {
    /// A machine real: an IEEE `f64`, as `MachinePrecision` in Mathematica.
    /// It carries no error bound (RFC 0001, "Machine reals are outside the
    /// guarantee").
    Machine,
    /// A big real with this many bits in its significand.
    Bits(NonZeroU32),
}

impl Precision {
    /// Bits in the significand of an `f64`.
    pub const MACHINE_BITS: u32 = f64::MANTISSA_DIGITS;

    /// The precision for `digits` decimal digits, as in ``1.5`30``.
    ///
    /// `None` unless `digits` is finite and positive, and the bits fit in a
    /// `u32` (about 1.29 billion digits).
    pub fn from_digits(digits: f64) -> Option<Precision> {
        precision_for_digits(digits, LOG2_10)
    }

    /// The number of significand bits: 53 for machine reals.
    pub fn bits(self) -> u32 {
        match self {
            Precision::Machine => Self::MACHINE_BITS,
            Precision::Bits(b) => b.get(),
        }
    }

    /// The precision in decimal digits, `bits * log10(2)`: about 15.95 for
    /// machine reals, as `$MachinePrecision` in Mathematica.
    pub fn digits(self) -> f64 {
        f64::from(self.bits()) * LOG10_2
    }
}

/// The precision of `digits` digits in a base with `log2_radix` bits per
/// digit: `ceil(digits * log2_radix)` bits. `None` unless `digits` is finite
/// and positive and the bits fit in a `u32`.
fn precision_for_digits(digits: f64, log2_radix: f64) -> Option<Precision> {
    if !(digits.is_finite() && digits > 0.0) {
        return None;
    }
    let bits = (digits * log2_radix).ceil();
    if bits > f64::from(u32::MAX) {
        return None;
    }
    NonZeroU32::new(bits as u32).map(Precision::Bits) // bits >= 1 here
}

/// An approximate real number: RT-Math's `Real`.
///
/// Either a **machine real** (an `f64`, fast, no error bound) or a **big
/// real** (a binary floating-point number with any number of bits). Every
/// operation on big reals is correctly rounded (to nearest, ties to even) at
/// the result's precision:
///
/// | Operands              | Result                                   |
/// |-----------------------|------------------------------------------|
/// | machine with anything | machine                                  |
/// | big with big          | big, with the lower of the two precisions |
///
/// A machine result that does not fit in an `f64`, too large (overflow) or
/// smaller than the smallest normal `f64` (underflow), becomes a big real
/// with 53 bits instead. Mathematica does the same on overflow but returns
/// `0.` on underflow; RT-Math never silently loses a value.
///
/// **Phase 1:** big reals carry an error radius that is always 0, so they
/// behave as plain fixed-precision numbers. Ball arithmetic (RFC 0001) fills
/// in the radius in Phase 3 without changing this API.
///
/// Machine reals are never infinite, NaN or `-0.`. `==` and `Hash` compare
/// structure, so `1.`, ``1.`20`` and ``1.`30`` are three different values:
/// they behave differently in arithmetic. [`Ord`] is RFC 0001's user order:
/// by exact value, then machine before big, then lower precision first.
#[derive(Clone)]
pub struct Real(Repr);

#[derive(Clone)]
enum Repr {
    /// Zero or a normal `f64`; never `-0.`.
    Machine(f64),
    /// Boxed so that `Real` stays two words.
    Big(Box<BigReal>),
}

#[derive(Clone, PartialEq, Eq)]
struct BigReal {
    /// The value, rounded to at most `bits` significant bits.
    mid: Mid,
    bits: NonZeroU32,
    /// The error bound around `mid`.
    rad: Radius,
}

/// The error radius of a big real. Always 0 in Phase 1; Phase 3 replaces
/// this with a rigorous upper bound (RFC 0001, "Number tower").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Radius;

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Real>() == 16);

/// 53 bits, the precision of big reals that come from machine arithmetic.
const MACHINE_BITS: NonZeroU32 = NonZeroU32::new(Precision::MACHINE_BITS).unwrap();

impl Real {
    /// A machine real with the value `x`.
    ///
    /// `None` if `x` is infinite or NaN. `-0.0` becomes `0.0`. A subnormal
    /// `x` (below the smallest normal `f64`) becomes a big real with 53 bits
    /// and the same value, like any other underflow.
    pub fn from_f64(x: f64) -> Option<Real> {
        if !x.is_finite() {
            return None;
        }
        Some(machine(x).unwrap_or_else(|| big(exact_f64(x), MACHINE_BITS)))
    }

    /// The value `r`, correctly rounded to `precision`.
    pub fn from_rational(r: &Rational, precision: Precision) -> Real {
        let num = Mid::new(r.numer().ibig().into_owned(), 0);
        let den = Mid::new(r.denom().ibig().into_owned(), 0);
        let mid = round_op(precision.bits(), |ctx| ctx.div(&num, &den))
            .expect("a quotient of integers is finite and in range");
        with_precision(mid, precision)
    }

    /// The value `n`, correctly rounded to `precision`.
    pub fn from_integer(n: &Integer, precision: Precision) -> Real {
        Real::from_rational(&Rational::from(n.clone()), precision)
    }

    /// The precision: [`Precision::Machine`] or the bits of a big real.
    pub fn precision(&self) -> Precision {
        match &self.0 {
            Repr::Machine(_) => Precision::Machine,
            Repr::Big(b) => Precision::Bits(b.bits),
        }
    }

    /// Is this a machine real?
    pub fn is_machine(&self) -> bool {
        matches!(self.0, Repr::Machine(_))
    }

    /// The `f64`, if this is a machine real.
    pub(crate) fn as_machine(&self) -> Option<f64> {
        match self.0 {
            Repr::Machine(x) => Some(x),
            Repr::Big(_) => None,
        }
    }

    /// Is this 0?
    pub fn is_zero(&self) -> bool {
        self.signum() == 0
    }

    /// Is this less than 0?
    pub fn is_negative(&self) -> bool {
        self.signum() < 0
    }

    /// Is this greater than 0?
    pub fn is_positive(&self) -> bool {
        self.signum() > 0
    }

    /// -1, 0 or 1, according to the sign.
    pub fn signum(&self) -> i32 {
        match &self.0 {
            Repr::Machine(x) => {
                if *x > 0.0 {
                    1
                } else if *x < 0.0 {
                    -1
                } else {
                    0
                }
            }
            Repr::Big(b) => mid_signum(&b.mid),
        }
    }

    /// The absolute value.
    pub fn abs(&self) -> Real {
        if self.is_negative() {
            -self
        } else {
            self.clone()
        }
    }

    /// The nearest `f64`, if it is a normal `f64` or the value is 0.
    /// `None` when the value lies outside the range of normal `f64`s.
    pub fn to_f64(&self) -> Option<f64> {
        match &self.0 {
            Repr::Machine(x) => Some(*x),
            Repr::Big(b) => mid_to_f64(&b.mid),
        }
    }

    /// The same value at another precision, correctly rounded.
    ///
    /// Raising the precision of a big real keeps its value (the new bits are
    /// zeros), like `SetPrecision` in Mathematica. Converting to
    /// [`Precision::Machine`] gives a big real with 53 bits when the value
    /// lies outside the range of normal `f64`s.
    pub fn to_precision(&self, precision: Precision) -> Real {
        let mid = match &self.0 {
            Repr::Machine(x) => {
                if precision == Precision::Machine {
                    return self.clone();
                }
                exact_f64(*x)
            }
            Repr::Big(b) => b.mid.clone(),
        };
        with_precision(round(mid, precision.bits()), precision)
    }

    /// The exact value as a fraction. Every binary floating-point value is
    /// one: `0.1` is exactly `3602879701896397/36028797018963968`.
    ///
    /// Allocates about `|exponent|` bits, so it is crate-internal until a
    /// caller needs it and bounds the exponent first.
    #[cfg_attr(not(test), expect(dead_code, reason = "only tests need it so far"))]
    pub(crate) fn to_rational(&self) -> Rational {
        let mid = match &self.0 {
            Repr::Machine(x) => exact_f64(*x),
            Repr::Big(b) => b.mid.clone(),
        };
        let sig = Integer::from_ibig(mid.significand().clone());
        let two_to = |e: isize| {
            Integer::from(2)
                .pow(e.unsigned_abs() as u64)
                .expect("2^e is defined")
        };
        let exp = mid.exponent();
        if exp >= 0 {
            Rational::from(sig * two_to(exp))
        } else {
            Rational::new(sig, two_to(exp)).expect("2^e is nonzero")
        }
    }

    /// The greatest integer `<= self`, like `Floor`: `Floor[-0.5] == -1`.
    ///
    /// The integer has as many bits as the real's exponent: `Floor[1.*^400]`
    /// is exact. Limits on its size are the evaluator's job.
    ///
    /// # Errors
    ///
    /// None yet. With the error bounds of Phase 3, a real whose bounds
    /// contain an integer will have no certain floor.
    pub fn floor(&self) -> Result<Integer, NumError> {
        Ok(self.to_integer_by(Rational::floor))
    }

    /// The least integer `>= self`, like `Ceiling`. See [`floor`](Self::floor).
    ///
    /// # Errors
    ///
    /// As for [`floor`](Self::floor).
    pub fn ceil(&self) -> Result<Integer, NumError> {
        Ok(self.to_integer_by(Rational::ceil))
    }

    /// The nearest integer, ties to even, like `Round`: `Round[2.5] == 2`,
    /// `Round[-2.5] == -2`. See [`floor`](Self::floor).
    ///
    /// # Errors
    ///
    /// As for [`floor`](Self::floor).
    pub fn round(&self) -> Result<Integer, NumError> {
        Ok(self.to_integer_by(Rational::round))
    }

    /// `rule` applied to the exact value, without building a huge fraction
    /// for a tiny value.
    fn to_integer_by(&self, rule: fn(&Rational) -> Integer) -> Integer {
        let mid = exact_mid(self);
        let sig = mid.significand();
        let e = mid.exponent();
        if e >= 0 {
            // A whole number: every rule gives it back.
            return Integer::from_ibig(sig << e as usize);
        }
        let shift = e.unsigned_abs();
        let value = if shift > sig.unsigned_abs().bit_len() + 1 {
            // 0 < |self| < 1/4: every rule treats it like ±1/4.
            Rational::new(Integer::from(mid_signum(&mid)), Integer::from(4))
        } else {
            let den = Integer::from(2).pow(shift as u64).expect("small power");
            Rational::new(Integer::from_ibig(sig.clone()), den)
        };
        rule(&value.expect("nonzero denominator"))
    }

    /// `self + other`. See the type documentation for the precision rules.
    ///
    /// # Errors
    ///
    /// [`NumError::Overflow`] or [`NumError::Underflow`] if a big result
    /// lies beyond the exponent range of big reals (about `2^(±2^63)`).
    pub fn checked_add(&self, other: &Real) -> Result<Real, NumError> {
        binary_op(self, other, Op::Add)
    }

    /// `self - other`. See [`checked_add`](Self::checked_add).
    ///
    /// # Errors
    ///
    /// As for [`checked_add`](Self::checked_add).
    pub fn checked_sub(&self, other: &Real) -> Result<Real, NumError> {
        binary_op(self, other, Op::Sub)
    }

    /// `self * other`. See [`checked_add`](Self::checked_add).
    ///
    /// # Errors
    ///
    /// As for [`checked_add`](Self::checked_add).
    pub fn checked_mul(&self, other: &Real) -> Result<Real, NumError> {
        binary_op(self, other, Op::Mul)
    }

    /// `self / other`. See [`checked_add`](Self::checked_add).
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `other` is 0, or
    /// [`NumError::Indeterminate`] if both are 0; otherwise as for
    /// [`checked_add`](Self::checked_add).
    pub fn checked_div(&self, other: &Real) -> Result<Real, NumError> {
        NumError::check_division(self.is_zero(), other.is_zero())?;
        binary_op(self, other, Op::Div)
    }
}

// --- Construction helpers --------------------------------------------------

/// A machine real, if `x` is 0 or a normal `f64`. Turns `-0.0` into `0.0`.
fn machine(x: f64) -> Option<Real> {
    if x == 0.0 {
        Some(Real(Repr::Machine(0.0)))
    } else if x.is_normal() {
        Some(Real(Repr::Machine(x)))
    } else {
        None
    }
}

/// A big real. `mid` must already be rounded to `bits`.
fn big(mid: Mid, bits: NonZeroU32) -> Real {
    Real(Repr::Big(Box::new(BigReal {
        mid,
        bits,
        rad: Radius,
    })))
}

/// The real with value `mid` (already rounded to `precision`'s bits): a
/// machine real if requested and in range, otherwise a big real.
fn with_precision(mid: Mid, precision: Precision) -> Real {
    match precision {
        Precision::Machine => mid_to_f64(&mid)
            .and_then(machine)
            .unwrap_or_else(|| big(mid, MACHINE_BITS)),
        Precision::Bits(bits) => big(mid, bits),
    }
}

/// The exact value of a finite `f64`.
fn exact_f64(x: f64) -> Mid {
    Float::try_from(x)
        .expect("finite f64 converts exactly")
        .into_repr()
}

/// -1, 0 or 1, according to the sign of `mid`.
fn mid_signum(mid: &Mid) -> i32 {
    let s = mid.significand();
    if *s == IBig::ZERO {
        0
    } else if s.sign() == Sign::Negative {
        -1
    } else {
        1
    }
}

/// The nearest `f64` to `mid`, if it is a normal `f64` or `mid` is 0.
fn mid_to_f64(mid: &Mid) -> Option<f64> {
    let x = mid.to_f64().value();
    if x.is_normal() || (x == 0.0 && mid_signum(mid) == 0) {
        Some(x)
    } else {
        None
    }
}

/// `mid` correctly rounded to `bits`.
fn round(mid: Mid, bits: u32) -> Mid {
    Float::from_repr(mid, Context::new(0)) // 0 = unlimited: holds `mid` exactly
        .with_precision(bits as usize)
        .value()
        .into_repr()
}

/// Runs a correctly rounded backend operation at `bits` of precision.
fn round_op(
    bits: u32,
    f: impl FnOnce(&Context<HalfEven>) -> dashu_float::FpResult<Float>,
) -> Result<Mid, NumError> {
    f(&Context::new(bits as usize))
        .map(|rounded| rounded.value().into_repr())
        .map_err(|e| match e {
            FpError::Overflow(_) => NumError::Overflow,
            FpError::Underflow(_) => NumError::Underflow,
            // Inputs are always finite and divisors nonzero.
            other => unreachable!("big real operation failed: {other}"),
        })
}

// --- Arithmetic ------------------------------------------------------------

/// An arithmetic operation.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

fn binary_op(a: &Real, b: &Real, op: Op) -> Result<Real, NumError> {
    match (&a.0, &b.0) {
        (Repr::Big(x), Repr::Big(y)) => {
            let bits = x.bits.min(y.bits);
            let mid = op_rounded(&x.mid, &y.mid, op, bits.get())?;
            Ok(big(mid, bits))
        }
        // At least one machine real: the result is a machine real.
        _ => match (a.to_f64(), b.to_f64()) {
            (Some(x), Some(y)) => machine_op(x, y, op),
            // A big operand outside the f64 range: compute exactly, round to
            // 53 bits, and keep it machine if the result fits after all
            // (e.g. 1.*^400 / 1.*^399).
            _ => {
                let (x, y) = (exact_mid(a), exact_mid(b));
                let mid = op_rounded(&x, &y, op, Precision::MACHINE_BITS)?;
                Ok(with_precision(mid, Precision::Machine))
            }
        },
    }
}

/// The exact value of any real.
fn exact_mid(x: &Real) -> Mid {
    match &x.0 {
        Repr::Machine(x) => exact_f64(*x),
        Repr::Big(b) => b.mid.clone(),
    }
}

/// `x op y`, correctly rounded to `bits`.
fn op_rounded(x: &Mid, y: &Mid, op: Op, bits: u32) -> Result<Mid, NumError> {
    match op {
        Op::Add => sum_rounded(x, y, bits),
        Op::Sub => sum_rounded(x, &negated(y), bits),
        Op::Mul => round_op(bits, |ctx| ctx.mul(x, y)),
        Op::Div => round_op(bits, |ctx| ctx.div(x, y)),
    }
}

/// `x + y`, correctly rounded to `bits`.
///
/// Formed here instead of with the backend's `Context::add`/`sub`:
/// dashu-float 0.6.3 returns a wrongly rounded sum, one bit too wide, for
/// about 1 in 10 random inputs (its multiplication, division and rounding
/// were correct in the same test). The exact sum is formed here and rounded
/// once with the backend's rounding.
fn sum_rounded(x: &Mid, y: &Mid, bits: u32) -> Result<Mid, NumError> {
    if mid_signum(x) == 0 {
        return Ok(round(y.clone(), bits));
    }
    if mid_signum(y) == 0 {
        return Ok(round(x.clone(), bits));
    }
    // Let x be the operand whose leading bit is higher.
    let (x, y) = if lead(x) >= lead(y) { (x, y) } else { (y, x) };
    // Every point near x where rounding to `bits` can change (representable
    // values and midpoints, also in the binade below x) is a multiple of
    // 2^g, and so is x. A y with |y| < 2^g therefore changes the rounded sum
    // only through its sign, and can be replaced by ±2^(g-1). This keeps the
    // exact sum small even for sums like 2^(2^62) + 1.
    let g = (x.exponent() as i128).min(lead(x) - i128::from(bits) - 2);
    let stand_in;
    let y = if lead(y) <= g {
        let e = isize::try_from(g - 1).map_err(|_| NumError::Underflow)?;
        stand_in = Mid::new(IBig::from(mid_signum(y)), e);
        &stand_in
    } else {
        y
    };
    let e = x.exponent().min(y.exponent());
    let aligned = |m: &Mid| m.significand() << (m.exponent() - e) as usize;
    Ok(round(Mid::new(aligned(x) + aligned(y), e), bits))
}

/// The position just above the leading bit: `|mid| < 2^lead(mid)`. Reads
/// the significand's words, without copying it.
fn lead(mid: &Mid) -> i128 {
    let (_, words) = mid.significand().as_sign_words();
    let len = words.last().map_or(0, |top| {
        words.len() as i128 * i128::from(dashu_int::Word::BITS) - i128::from(top.leading_zeros())
    });
    mid.exponent() as i128 + len
}

/// `-mid`.
fn negated(mid: &Mid) -> Mid {
    Mid::new(-mid.significand().clone(), mid.exponent())
}

/// IEEE arithmetic on two machine reals, with overflow and underflow turned
/// into a big real with 53 bits.
fn machine_op(x: f64, y: f64, op: Op) -> Result<Real, NumError> {
    let (r, zero_is_exact) = match op {
        // With normal or zero inputs, a sum is 0 only when it is exactly 0.
        Op::Add => (x + y, true),
        Op::Sub => (x - y, true),
        // A nonzero product or quotient that comes out 0 has underflowed.
        Op::Mul => (x * y, x == 0.0 || y == 0.0),
        Op::Div => (x / y, x == 0.0),
    };
    if r.is_normal() || (r == 0.0 && zero_is_exact) {
        return Ok(machine(r).expect("normal or zero"));
    }
    // Overflow (r is infinite) or underflow (r is subnormal or a false 0):
    // redo the operation exactly and round once to 53 bits.
    let mid = op_rounded(&exact_f64(x), &exact_f64(y), op, Precision::MACHINE_BITS)?;
    Ok(with_precision(mid, Precision::Machine))
}

impl Neg for &Real {
    type Output = Real;
    fn neg(self) -> Real {
        match &self.0 {
            Repr::Machine(x) => machine(-x).expect("negation keeps zero and normal values"),
            Repr::Big(b) => big(negated(&b.mid), b.bits),
        }
    }
}

impl Neg for Real {
    type Output = Real;
    fn neg(self) -> Real {
        -&self
    }
}

// --- Equality, hashing and order -------------------------------------------

impl PartialEq for Real {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            // No NaN and no -0., so bit equality is value equality.
            (Repr::Machine(a), Repr::Machine(b)) => a.to_bits() == b.to_bits(),
            (Repr::Big(a), Repr::Big(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Real {}

impl Hash for Real {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match &self.0 {
            Repr::Machine(x) => {
                0u8.hash(state);
                x.to_bits().hash(state);
            }
            Repr::Big(b) => {
                1u8.hash(state);
                // `Mid` is normalized (no trailing zero bits), so equal
                // values have equal parts.
                b.mid.significand().hash(state);
                b.mid.exponent().hash(state);
                b.bits.hash(state);
                b.rad.hash(state);
            }
        }
    }
}

impl Ord for Real {
    fn cmp(&self, other: &Self) -> Ordering {
        let by_value = match (&self.0, &other.0) {
            (Repr::Machine(a), Repr::Machine(b)) => a.partial_cmp(b).expect("never NaN"),
            _ => exact_mid(self).cmp(&exact_mid(other)),
        };
        // Equal values: machine first, then lower precision first, so the
        // order is total and agrees with `==`.
        by_value.then_with(|| match (&self.0, &other.0) {
            (Repr::Machine(_), Repr::Machine(_)) => Ordering::Equal,
            (Repr::Machine(_), Repr::Big(_)) => Ordering::Less,
            (Repr::Big(_), Repr::Machine(_)) => Ordering::Greater,
            (Repr::Big(a), Repr::Big(b)) => a.bits.cmp(&b.bits),
        })
    }
}

impl PartialOrd for Real {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Debug for Real {
    /// The exact stored form, for debugging. [`Display`](fmt::Display)
    /// gives the decimal text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Machine(x) => write!(f, "Real({x:?})"),
            Repr::Big(b) => write!(
                f,
                "Real({} * 2^{}, {} bits)",
                b.mid.significand(),
                b.mid.exponent(),
                b.bits
            ),
        }
    }
}

mod approx;
mod cpow;
pub(crate) mod elementary;
mod exact;
mod pow;
mod scale;
mod sums;
mod text;

#[cfg(test)]
pub(crate) use cpow::ratio_rounded;
pub(crate) use cpow::{half_pow as complex_half_pow, pow as complex_pow};
pub(crate) use exact::{cmp_exact, exact_op};
pub(crate) use sums::{Exact, complex_product, hypot, ratio};

#[cfg(test)]
mod tests;
