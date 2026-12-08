// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Any number, with arithmetic across the number types.

use core::cmp::Ordering;
use core::fmt;
use core::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};
use std::borrow::Cow;

use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;

/// A number of any type, as stored in an expression: an [`Integer`] or a
/// [`Rational`]. (Reals join in Phase 1, step 5.)
///
/// Arithmetic works across types and always gives the simplest type that
/// holds the result: `1/2 + 1/2` is the `Integer` 1, never the fraction
/// `1/1`. This enforces RFC 0001's rule that an expression never holds a
/// rational with denominator 1. The variants are private so the rule cannot
/// be bypassed; read a value with [`as_integer`](Self::as_integer) and
/// [`as_rational`](Self::as_rational).
///
/// Each value therefore has one representation, so the derived `==` and
/// `Hash` are correct. [`Ord`] is the order by numeric value.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Number(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    Integer(Integer),
    /// Only fractions whose denominator is greater than 1.
    Rational(Rational),
}

impl Number {
    /// 0
    pub const ZERO: Number = Number(Repr::Integer(Integer::ZERO));
    /// 1
    pub const ONE: Number = Number(Repr::Integer(Integer::ONE));
    /// -1
    pub const MINUS_ONE: Number = Number(Repr::Integer(Integer::MINUS_ONE));

    /// The value, if it is an integer.
    pub fn as_integer(&self) -> Option<&Integer> {
        match &self.0 {
            Repr::Integer(n) => Some(n),
            Repr::Rational(_) => None,
        }
    }

    /// The value, if it is a fraction that is not a whole number.
    pub fn as_rational(&self) -> Option<&Rational> {
        match &self.0 {
            Repr::Integer(_) => None,
            Repr::Rational(r) => Some(r),
        }
    }

    /// The exact value as a fraction, borrowed when it already is one.
    fn rational(&self) -> Cow<'_, Rational> {
        match &self.0 {
            Repr::Integer(n) => Cow::Owned(Rational::from(n.clone())),
            Repr::Rational(r) => Cow::Borrowed(r),
        }
    }

    /// Is this 0?
    pub fn is_zero(&self) -> bool {
        matches!(&self.0, Repr::Integer(n) if n.is_zero())
    }

    /// Is this 1?
    pub fn is_one(&self) -> bool {
        matches!(&self.0, Repr::Integer(n) if n.is_one())
    }

    /// Is this -1?
    fn is_minus_one(&self) -> bool {
        matches!(&self.0, Repr::Integer(n) if n.to_i64() == Some(-1))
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
            Repr::Integer(n) => n.signum(),
            Repr::Rational(r) => r.signum(),
        }
    }

    /// The absolute value.
    pub fn abs(&self) -> Number {
        match &self.0 {
            Repr::Integer(n) => Number::from(n.abs()),
            Repr::Rational(r) => Number(Repr::Rational(r.abs())),
        }
    }

    /// `1/self`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `self` is 0.
    pub fn recip(&self) -> Result<Number, NumError> {
        Ok(Number::from(self.rational().recip()?))
    }

    /// `self / d`. There is no `/` operator, because division can fail.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `d` is 0, or
    /// [`NumError::Indeterminate`] if both are 0.
    pub fn checked_div(&self, d: &Number) -> Result<Number, NumError> {
        if let (Repr::Integer(a), Repr::Integer(b)) = (&self.0, &d.0) {
            return Ok(Number::from(Rational::new(a.clone(), b.clone())?));
        }
        Ok(Number::from(self.rational().checked_div(&d.rational())?))
    }

    /// `self` raised to the power `exp`, when the result is an exact number.
    ///
    /// - `Ok(Some(x))`: the exact result. `4^(1/2) == 2`, `(4/9)^(-3/2) ==
    ///   27/8`, `(-1)^(10^30) == 1`.
    /// - `Ok(None)`: the result is not a rational number, so the expression
    ///   should stay symbolic: `2^(1/2)`, and any fractional power of a
    ///   negative number (`(-8)^(1/3)` is complex, as in Mathematica). Taking
    ///   out perfect-power factors (`12^(1/2) == 2*3^(1/2)`) needs
    ///   factorization and is left to the evaluator.
    ///
    /// There is no size limit here; see [`Integer::pow`].
    ///
    /// # Errors
    ///
    /// - [`NumError::Indeterminate`] for `0^0`.
    /// - [`NumError::DivisionByZero`] for a negative power of 0, such as
    ///   `0^-1` or `0^(-1/2)`.
    /// - [`NumError::Overflow`] if the result could not fit in memory at all,
    ///   such as `2^(2^70)`.
    pub fn pow(&self, exp: &Number) -> Result<Option<Number>, NumError> {
        NumError::check_power(self.is_zero(), exp.signum().cmp(&0))?;
        match &exp.0 {
            Repr::Integer(e) => self.pow_integer(e).map(Some),
            Repr::Rational(e) => self.pow_fraction(e),
        }
    }

    /// `self^e` for an integer `e`, already checked by `check_power`.
    fn pow_integer(&self, e: &Integer) -> Result<Number, NumError> {
        // Bases whose powers never grow take exponents of any size.
        if self.is_zero() || self.is_one() {
            return Ok(self.clone()); // e > 0 when self is 0
        }
        if self.is_minus_one() {
            return Ok(if e.is_even() {
                Number::ONE
            } else {
                Number::MINUS_ONE
            });
        }
        // self is not 0 or ±1, so its numerator or denominator is at least 2
        // and the result has at least |e| bits.
        let n = e.abs().to_u64().ok_or(NumError::Overflow)?;
        let base = if e.is_negative() {
            self.recip()?
        } else {
            self.clone()
        };
        Ok(match base.0 {
            Repr::Integer(b) => Number::from(b.pow(n)?),
            Repr::Rational(b) => Number::from(b.pow(n)?), // b^0 == 1/1 is whole
        })
    }

    /// `self^(p/q)` for a fraction with `q > 1`, already checked by
    /// `check_power`.
    fn pow_fraction(&self, e: &Rational) -> Result<Option<Number>, NumError> {
        if self.is_zero() || self.is_one() {
            return Ok(Some(self.clone())); // e > 0 when self is 0
        }
        if self.is_negative() {
            // The principal root of a negative number is complex.
            return Ok(None);
        }
        // self > 0 and self != 1: self = a/b is the q-th power of a rational
        // exactly when a and b are both perfect q-th powers. One of them is
        // at least 2, and a perfect q-th power >= 2 has at least q bits, so a
        // q beyond usize cannot have an exact root.
        let Some(q) = e.denom().to_u64().and_then(|q| usize::try_from(q).ok()) else {
            return Ok(None);
        };
        let base = self.rational();
        let (Some(a), Some(b)) = (base.numer().root_exact(q), base.denom().root_exact(q)) else {
            return Ok(None);
        };
        // a/b is in lowest terms because the base was.
        let root = Number::from(Rational::new(a, b).expect("denominator is positive"));
        root.pow_integer(e.numer()).map(Some)
    }
}

impl Default for Number {
    fn default() -> Self {
        Number::ZERO
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Integer(n) => fmt::Display::fmt(n, f),
            Repr::Rational(r) => fmt::Display::fmt(r, f),
        }
    }
}

impl fmt::Debug for Number {
    /// The inner value's debug form: `Integer(5)` or `Rational(1/3)`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Integer(n) => fmt::Debug::fmt(n, f),
            Repr::Rational(r) => fmt::Debug::fmt(r, f),
        }
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Repr::Integer(a), Repr::Integer(b)) => a.cmp(b),
            _ => self.rational().cmp(&other.rational()),
        }
    }
}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// --- Conversions -----------------------------------------------------------

impl From<Integer> for Number {
    fn from(n: Integer) -> Self {
        Number(Repr::Integer(n))
    }
}

impl From<Rational> for Number {
    /// A whole fraction becomes an [`Integer`].
    fn from(r: Rational) -> Self {
        if r.is_integer() {
            Number(Repr::Integer(r.into_parts().0))
        } else {
            Number(Repr::Rational(r))
        }
    }
}

macro_rules! from_primitive {
    ($($t:ty),*) => {$(
        impl From<$t> for Number {
            fn from(n: $t) -> Self {
                Number::from(Integer::from(n))
            }
        }
    )*};
}
from_primitive!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

// --- Arithmetic ------------------------------------------------------------
//
// Two integers use integer arithmetic directly. Anything else is computed as
// fractions, and `From<Rational>` turns a whole result back into an Integer.

fn add(a: &Number, b: &Number) -> Number {
    if let (Repr::Integer(x), Repr::Integer(y)) = (&a.0, &b.0) {
        return Number::from(x + y);
    }
    Number::from(&*a.rational() + &*b.rational())
}

fn sub(a: &Number, b: &Number) -> Number {
    if let (Repr::Integer(x), Repr::Integer(y)) = (&a.0, &b.0) {
        return Number::from(x - y);
    }
    Number::from(&*a.rational() - &*b.rational())
}

fn mul(a: &Number, b: &Number) -> Number {
    if let (Repr::Integer(x), Repr::Integer(y)) = (&a.0, &b.0) {
        return Number::from(x * y);
    }
    Number::from(&*a.rational() * &*b.rational())
}

/// Implements an operator for every combination of owned and borrowed
/// operands, plus its assigning form, all through one function on references.
macro_rules! binop {
    ($Trait:ident, $method:ident, $AssignTrait:ident, $assign:ident, $f:ident) => {
        impl $Trait<&Number> for &Number {
            type Output = Number;
            fn $method(self, rhs: &Number) -> Number {
                $f(self, rhs)
            }
        }
        impl $Trait<Number> for &Number {
            type Output = Number;
            fn $method(self, rhs: Number) -> Number {
                $f(self, &rhs)
            }
        }
        impl $Trait<&Number> for Number {
            type Output = Number;
            fn $method(self, rhs: &Number) -> Number {
                $f(&self, rhs)
            }
        }
        impl $Trait<Number> for Number {
            type Output = Number;
            fn $method(self, rhs: Number) -> Number {
                $f(&self, &rhs)
            }
        }
        impl $AssignTrait<&Number> for Number {
            fn $assign(&mut self, rhs: &Number) {
                *self = $f(self, rhs);
            }
        }
        impl $AssignTrait<Number> for Number {
            fn $assign(&mut self, rhs: Number) {
                *self = $f(self, &rhs);
            }
        }
    };
}
binop!(Add, add, AddAssign, add_assign, add);
binop!(Sub, sub, SubAssign, sub_assign, sub);
binop!(Mul, mul, MulAssign, mul_assign, mul);

impl Neg for &Number {
    type Output = Number;
    fn neg(self) -> Number {
        match &self.0 {
            Repr::Integer(n) => Number(Repr::Integer(-n)),
            Repr::Rational(r) => Number(Repr::Rational(-r)),
        }
    }
}

impl Neg for Number {
    type Output = Number;
    fn neg(self) -> Number {
        -&self
    }
}

#[cfg(test)]
mod tests;
