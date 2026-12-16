// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Integers of any size, with a machine-word fast path.

use core::cmp::Ordering;
use core::fmt;
use core::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};
use core::str::FromStr;
use std::borrow::Cow;

use dashu_int::ops::Gcd;
use dashu_int::{IBig, Sign};

use crate::error::{NumError, ParseNumberError};

/// An integer of any size: RT-Math's `Integer`.
///
/// Values that fit in an `i64` are stored inline and use plain machine
/// arithmetic. Larger values are stored on the heap. Operations switch between
/// the two automatically: `i64::MAX + 1` gives a big integer, and subtracting
/// 1 again gives a small one.
///
/// Every value has exactly **one** representation (a value is stored as big
/// only if it does not fit in an `i64`), so equality and hashing compare the
/// stored form directly.
///
/// [`Ord`] is the order by numeric value. Hashes are for in-memory tables
/// only: they are not stable across versions and are never written to disk
/// (RFC 0001, "Canonical order").
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Integer(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    /// Every value in `i64` range.
    Small(i64),
    /// Only values outside `i64` range. Boxed so that `Integer` stays two
    /// words: big values are rare, and small ones should be cheap to move.
    Big(Box<IBig>),
}

// Keep `Integer` at two words (tag + payload). Expression nodes embed it, so
// growing it costs memory on every number in every expression.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Integer>() == 16);

impl Integer {
    /// 0
    pub const ZERO: Integer = Integer(Repr::Small(0));
    /// 1
    pub const ONE: Integer = Integer(Repr::Small(1));
    /// -1
    pub const MINUS_ONE: Integer = Integer(Repr::Small(-1));

    /// Wraps a backend integer, choosing the small form when it fits.
    pub(crate) fn from_ibig(n: IBig) -> Integer {
        match i64::try_from(&n) {
            Ok(s) => Integer(Repr::Small(s)),
            Err(_) => Integer(Repr::Big(Box::new(n))),
        }
    }

    /// The value as a backend integer (borrowed if already big).
    pub(crate) fn ibig(&self) -> Cow<'_, IBig> {
        match &self.0 {
            Repr::Small(n) => Cow::Owned(IBig::from(*n)),
            Repr::Big(b) => Cow::Borrowed(b),
        }
    }

    /// Is this 0?
    pub fn is_zero(&self) -> bool {
        matches!(self.0, Repr::Small(0))
    }

    /// Is this 1?
    pub fn is_one(&self) -> bool {
        matches!(self.0, Repr::Small(1))
    }

    /// Is this less than 0?
    pub fn is_negative(&self) -> bool {
        match &self.0 {
            Repr::Small(n) => *n < 0,
            Repr::Big(b) => b.sign() == Sign::Negative,
        }
    }

    /// Is this greater than 0?
    pub fn is_positive(&self) -> bool {
        match &self.0 {
            Repr::Small(n) => *n > 0,
            Repr::Big(b) => b.sign() == Sign::Positive,
        }
    }

    /// -1, 0 or 1, according to the sign.
    pub fn signum(&self) -> i32 {
        match &self.0 {
            Repr::Small(n) => n.signum() as i32,
            Repr::Big(b) => match b.sign() {
                Sign::Positive => 1,
                Sign::Negative => -1,
            },
        }
    }

    /// Is this divisible by 2?
    pub fn is_even(&self) -> bool {
        match &self.0 {
            Repr::Small(n) => n % 2 == 0,
            Repr::Big(b) => &**b % IBig::from(2u8) == IBig::ZERO,
        }
    }

    /// Is this not divisible by 2?
    pub fn is_odd(&self) -> bool {
        !self.is_even()
    }

    /// The value as an `i64`, if it fits.
    pub fn to_i64(&self) -> Option<i64> {
        match self.0 {
            Repr::Small(n) => Some(n),
            Repr::Big(_) => None,
        }
    }

    /// The value as a `u64`, if it fits.
    pub fn to_u64(&self) -> Option<u64> {
        match &self.0 {
            Repr::Small(n) => u64::try_from(*n).ok(),
            Repr::Big(b) => u64::try_from(&**b).ok(),
        }
    }

    /// The number of bits of the absolute value: 0 for 0, 1 for ±1, 10
    /// for ±1000.
    pub fn bit_len(&self) -> u64 {
        match &self.0 {
            Repr::Small(n) => u64::from(64 - n.unsigned_abs().leading_zeros()),
            Repr::Big(b) => {
                use dashu_int::ops::{BitTest, UnsignedAbs};
                (&**b).unsigned_abs().bit_len() as u64
            }
        }
    }

    /// The absolute value.
    pub fn abs(&self) -> Integer {
        if self.is_negative() {
            -self
        } else {
            self.clone()
        }
    }

    /// Quotient and remainder of division **rounding toward −∞**, like
    /// `Quotient[a, d]` and `Mod[a, d]`: the remainder is 0 or has the sign
    /// of `d`, and `a == q*d + r` with `|r| < |d|`.
    ///
    /// This differs from Rust's `/` and `%` on primitives, which round toward
    /// zero: `-7 / 2 == -3` in Rust, but `Quotient[-7, 2] == -4`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `d` is 0, or [`NumError::Indeterminate`]
    /// if both are 0.
    pub fn div_rem_floor(&self, d: &Integer) -> Result<(Integer, Integer), NumError> {
        NumError::check_division(self.is_zero(), d.is_zero())?;
        Ok(match (&self.0, &d.0) {
            (Repr::Small(a), Repr::Small(b)) => {
                let (a, b) = (*a, *b);
                if a == i64::MIN && b == -1 {
                    // The only i64 division that overflows: the quotient is 2^63.
                    (Integer::from(-i128::from(a)), Integer::ZERO)
                } else {
                    let (q, r) = (a / b, a % b);
                    // Rust rounds toward zero. When the remainder's sign differs
                    // from the divisor's, step the quotient down by one. Neither
                    // step overflows: here |q| <= 2^62 and r, b have opposite signs.
                    if r != 0 && (r < 0) != (b < 0) {
                        (Integer::from(q - 1), Integer::from(r + b))
                    } else {
                        (Integer::from(q), Integer::from(r))
                    }
                }
            }
            _ => {
                let (a, b) = (self.ibig(), d.ibig());
                let (mut q, mut r) = (&*a / &*b, &*a % &*b);
                if r != IBig::ZERO && r.sign() != b.sign() {
                    q -= IBig::ONE;
                    r += &*b;
                }
                (Integer::from_ibig(q), Integer::from_ibig(r))
            }
        })
    }

    /// Quotient rounding toward −∞, like `Quotient[a, d]`.
    /// See [`div_rem_floor`](Self::div_rem_floor).
    ///
    /// # Errors
    ///
    /// As for [`div_rem_floor`](Self::div_rem_floor).
    pub fn div_floor(&self, d: &Integer) -> Result<Integer, NumError> {
        self.div_rem_floor(d).map(|(q, _)| q)
    }

    /// Remainder with the sign of `d`, like `Mod[a, d]`.
    /// See [`div_rem_floor`](Self::div_rem_floor).
    ///
    /// # Errors
    ///
    /// As for [`div_rem_floor`](Self::div_rem_floor).
    pub fn rem_floor(&self, d: &Integer) -> Result<Integer, NumError> {
        self.div_rem_floor(d).map(|(_, r)| r)
    }

    /// `self / d` for a nonzero `d` that is known to divide `self` exactly.
    ///
    /// # Panics
    ///
    /// If `d` is 0. Gives a wrong result (checked in debug builds) if `d` does
    /// not divide `self`.
    pub(crate) fn div_exact(&self, d: &Integer) -> Integer {
        assert!(!d.is_zero(), "div_exact by zero");
        debug_assert!(
            self.rem_floor(d).is_ok_and(|r| r.is_zero()),
            "div_exact: {d} does not divide {self}"
        );
        match (&self.0, &d.0) {
            (Repr::Small(a), Repr::Small(b)) => match a.checked_div(*b) {
                Some(q) => Integer::from(q),
                None => Integer::from(-i128::from(*a)), // i64::MIN / -1
            },
            _ => Integer::from_ibig(&*self.ibig() / &*d.ibig()),
        }
    }

    /// `self` raised to the power `exp`.
    ///
    /// There is no size limit here: `2.pow(1 << 32)` needs 512 MiB. Limits on
    /// result size are the evaluator's policy, checked before calling this.
    ///
    /// # Errors
    ///
    /// [`NumError::Indeterminate`] for `0^0` (RFC 0002, deviation 4), and
    /// [`NumError::Overflow`] if the result could not fit in memory at all
    /// (`exp` beyond `usize`, possible only on 32-bit targets).
    pub fn pow(&self, exp: u64) -> Result<Integer, NumError> {
        NumError::check_power(self.is_zero(), exp.cmp(&0))?;
        if exp == 0 {
            return Ok(Integer::ONE);
        }
        if let Repr::Small(n) = self.0 {
            match n {
                0 | 1 => return Ok(self.clone()),
                -1 => return Ok(Integer::from(if exp.is_multiple_of(2) { 1 } else { -1 })),
                _ => {
                    // |n| >= 2 here, so an exponent beyond u32 overflows i64
                    // anyway and goes straight to the big path.
                    if let Some(p) = u32::try_from(exp).ok().and_then(|e| n.checked_pow(e)) {
                        return Ok(Integer::from(p));
                    }
                }
            }
        }
        // |self| >= 2, so the result has at least `exp` bits.
        let exp = usize::try_from(exp).map_err(|_| NumError::Overflow)?;
        Ok(Integer::from_ibig(self.ibig().pow(exp)))
    }

    /// The exact `n`-th root of `self`, if `self >= 0` is a perfect `n`-th
    /// power: `root_exact(8, 3) == Some(2)`, `root_exact(9, 3) == None`.
    ///
    /// # Panics
    ///
    /// If `self` is negative or `n` is 0.
    pub fn root_exact(&self, n: usize) -> Option<Integer> {
        assert!(!self.is_negative() && n > 0, "root_exact({self}, {n})");
        if n == 1 || self.is_zero() || self.is_one() {
            return Some(self.clone());
        }
        let x = self.ibig();
        let r = x.nth_root(n); // rounded down
        (r.pow(n) == *x).then(|| Integer::from_ibig(r))
    }

    /// Greatest common divisor, never negative, like `GCD`.
    /// `gcd(0, 0) == 0` and `gcd(a, 0) == |a|`.
    pub fn gcd(&self, other: &Integer) -> Integer {
        match (&self.0, &other.0) {
            (Repr::Small(a), Repr::Small(b)) => {
                // Euclid on absolute values. The result can be 2^63 (e.g.
                // gcd(i64::MIN, 0)), which does not fit in i64; `From<u64>`
                // handles that.
                let (mut x, mut y) = (a.unsigned_abs(), b.unsigned_abs());
                while y != 0 {
                    (x, y) = (y, x % y);
                }
                Integer::from(x)
            }
            _ => Integer::from_ibig(IBig::from((&*self.ibig()).gcd(&*other.ibig()))),
        }
    }

    /// Least common multiple, never negative, like `LCM`.
    /// `lcm(a, 0) == 0`.
    pub fn lcm(&self, other: &Integer) -> Integer {
        if self.is_zero() || other.is_zero() {
            return Integer::ZERO;
        }
        (self.div_exact(&self.gcd(other)) * other).abs()
    }

    /// Reads an integer written in base `radix` (2 to 36), like `16^^ff`.
    ///
    /// Digits above 9 are letters in either case (`ff` = `FF`). An optional
    /// leading `+` or `-` is allowed; nothing else (no spaces, no `_`).
    ///
    /// # Errors
    ///
    /// See [`ParseNumberError`].
    pub fn from_str_radix(s: &str, radix: u32) -> Result<Integer, ParseNumberError> {
        ParseNumberError::check_radix(radix)?;
        // Validate here rather than trusting the backend, which accepts `_`.
        ParseNumberError::check_digits(s.strip_prefix(['+', '-']).unwrap_or(s), radix)?;
        if let Ok(n) = i64::from_str_radix(s, radix) {
            return Ok(Integer(Repr::Small(n)));
        }
        IBig::from_str_radix(s, radix)
            .map(Integer::from_ibig)
            .map_err(|_| ParseNumberError::InvalidDigit)
    }

    /// Writes the integer in base `radix` (2 to 36), with lowercase letters
    /// for digits above 9 and a leading `-` if negative. No base prefix.
    ///
    /// # Panics
    ///
    /// If `radix` is not between 2 and 36.
    pub fn to_string_radix(&self, radix: u32) -> String {
        if let Err(e) = ParseNumberError::check_radix(radix) {
            panic!("{e}");
        }
        self.ibig().in_radix(radix as u8).to_string() // radix <= 36: no truncation
    }
}

impl Default for Integer {
    fn default() -> Self {
        Integer::ZERO
    }
}

impl fmt::Display for Integer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Small(n) => fmt::Display::fmt(n, f),
            Repr::Big(b) => fmt::Display::fmt(&**b, f),
        }
    }
}

impl fmt::Debug for Integer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Integer({self})")
    }
}

impl FromStr for Integer {
    type Err = ParseNumberError;

    /// Reads a decimal integer. See [`Integer::from_str_radix`].
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Integer::from_str_radix(s, 10)
    }
}

impl Ord for Integer {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Repr::Small(a), Repr::Small(b)) => a.cmp(b),
            // A big value lies outside i64 range, so its sign decides.
            (Repr::Small(_), Repr::Big(b)) => match b.sign() {
                Sign::Positive => Ordering::Less,
                Sign::Negative => Ordering::Greater,
            },
            (Repr::Big(a), Repr::Small(_)) => match a.sign() {
                Sign::Positive => Ordering::Greater,
                Sign::Negative => Ordering::Less,
            },
            (Repr::Big(a), Repr::Big(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for Integer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// --- Conversions -----------------------------------------------------------

macro_rules! from_always_small {
    ($($t:ty),*) => {$(
        impl From<$t> for Integer {
            fn from(n: $t) -> Self {
                Integer(Repr::Small(i64::from(n)))
            }
        }
    )*};
}
from_always_small!(i8, i16, i32, i64, u8, u16, u32);

macro_rules! from_maybe_big {
    ($($t:ty),*) => {$(
        impl From<$t> for Integer {
            fn from(n: $t) -> Self {
                match i64::try_from(n) {
                    Ok(s) => Integer(Repr::Small(s)),
                    Err(_) => Integer(Repr::Big(Box::new(IBig::from(n)))),
                }
            }
        }
    )*};
}
from_maybe_big!(u64, u128, i128, usize, isize);

// --- Arithmetic ------------------------------------------------------------
//
// Each operation tries i64 first. On overflow it redoes the operation in i128,
// where i64 inputs cannot overflow, and only then allocates a big integer.
// Results of big operations go through `from_ibig`, which returns to the small
// form when the result fits.

fn add(a: &Integer, b: &Integer) -> Integer {
    if let (Repr::Small(x), Repr::Small(y)) = (&a.0, &b.0) {
        return match x.checked_add(*y) {
            Some(s) => Integer(Repr::Small(s)),
            None => Integer::from(i128::from(*x) + i128::from(*y)),
        };
    }
    Integer::from_ibig(&*a.ibig() + &*b.ibig())
}

fn sub(a: &Integer, b: &Integer) -> Integer {
    if let (Repr::Small(x), Repr::Small(y)) = (&a.0, &b.0) {
        return match x.checked_sub(*y) {
            Some(s) => Integer(Repr::Small(s)),
            None => Integer::from(i128::from(*x) - i128::from(*y)),
        };
    }
    Integer::from_ibig(&*a.ibig() - &*b.ibig())
}

fn mul(a: &Integer, b: &Integer) -> Integer {
    if let (Repr::Small(x), Repr::Small(y)) = (&a.0, &b.0) {
        return match x.checked_mul(*y) {
            Some(s) => Integer(Repr::Small(s)),
            None => Integer::from(i128::from(*x) * i128::from(*y)),
        };
    }
    Integer::from_ibig(&*a.ibig() * &*b.ibig())
}

/// Implements an operator for every combination of owned and borrowed
/// operands, plus its assigning form, all through one function on references.
macro_rules! binop {
    ($Trait:ident, $method:ident, $AssignTrait:ident, $assign:ident, $f:ident) => {
        impl $Trait<&Integer> for &Integer {
            type Output = Integer;
            fn $method(self, rhs: &Integer) -> Integer {
                $f(self, rhs)
            }
        }
        impl $Trait<Integer> for &Integer {
            type Output = Integer;
            fn $method(self, rhs: Integer) -> Integer {
                $f(self, &rhs)
            }
        }
        impl $Trait<&Integer> for Integer {
            type Output = Integer;
            fn $method(self, rhs: &Integer) -> Integer {
                $f(&self, rhs)
            }
        }
        impl $Trait<Integer> for Integer {
            type Output = Integer;
            fn $method(self, rhs: Integer) -> Integer {
                $f(&self, &rhs)
            }
        }
        impl $AssignTrait<&Integer> for Integer {
            fn $assign(&mut self, rhs: &Integer) {
                *self = $f(self, rhs);
            }
        }
        impl $AssignTrait<Integer> for Integer {
            fn $assign(&mut self, rhs: Integer) {
                *self = $f(self, &rhs);
            }
        }
    };
}
binop!(Add, add, AddAssign, add_assign, add);
binop!(Sub, sub, SubAssign, sub_assign, sub);
binop!(Mul, mul, MulAssign, mul_assign, mul);

impl Neg for &Integer {
    type Output = Integer;
    fn neg(self) -> Integer {
        match &self.0 {
            Repr::Small(n) => match n.checked_neg() {
                Some(m) => Integer(Repr::Small(m)),
                None => Integer::from(-i128::from(*n)), // -i64::MIN = 2^63
            },
            Repr::Big(b) => Integer::from_ibig(-&**b),
        }
    }
}

impl Neg for Integer {
    type Output = Integer;
    fn neg(self) -> Integer {
        -&self
    }
}

mod factors;
#[cfg(test)]
mod tests;
