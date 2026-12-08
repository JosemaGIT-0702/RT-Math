// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exact fractions.

use core::cmp::Ordering;
use core::fmt;
use core::ops::{Add, AddAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use crate::error::NumError;
use crate::integer::Integer;

/// An exact fraction `num/den`: the rational numbers ℚ.
///
/// Every value is kept in lowest terms with a positive denominator, so each
/// value has exactly **one** representation and the derived `==` and `Hash`
/// are correct: `6/(-4)` is stored as `-3/2`, and 0 as `0/1`.
///
/// Whole numbers are allowed (`n/1`), so arithmetic on `Rational`s always
/// gives a `Rational`, which is what algorithms over ℚ need. RFC 0001 also
/// requires that an expression never holds a rational with denominator 1:
/// that rule is applied when a number is stored in an expression, where a
/// whole `Rational` becomes an [`Integer`].
///
/// [`Ord`] is the order by numeric value.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Rational {
    /// Any integer; 0 only together with `den == 1`.
    num: Integer,
    /// Always positive, and coprime to `num`.
    den: Integer,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Rational>() == 32);

impl Rational {
    /// 0
    pub const ZERO: Rational = Rational {
        num: Integer::ZERO,
        den: Integer::ONE,
    };
    /// 1
    pub const ONE: Rational = Rational {
        num: Integer::ONE,
        den: Integer::ONE,
    };

    /// The fraction `num/den`, reduced to lowest terms.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `den` is 0, or
    /// [`NumError::Indeterminate`] if both are 0.
    pub fn new(num: Integer, den: Integer) -> Result<Rational, NumError> {
        NumError::check_division(num.is_zero(), den.is_zero())?;
        Ok(Rational::reduce(num, den))
    }

    /// Brings a fraction with nonzero `den` to lowest terms with `den > 0`.
    fn reduce(num: Integer, den: Integer) -> Rational {
        let g = num.gcd(&den); // > 0, because den != 0
        let (num, den) = (div_by(num, &g), div_by(den, &g));
        if den.is_negative() {
            Rational {
                num: -num,
                den: -den,
            }
        } else {
            Rational { num, den }
        }
    }

    /// The numerator: carries the sign.
    pub fn numer(&self) -> &Integer {
        &self.num
    }

    /// The denominator: always positive.
    pub fn denom(&self) -> &Integer {
        &self.den
    }

    /// Numerator and denominator, in lowest terms with `den > 0`.
    pub fn into_parts(self) -> (Integer, Integer) {
        (self.num, self.den)
    }

    /// Is the denominator 1?
    pub fn is_integer(&self) -> bool {
        self.den.is_one()
    }

    /// The value as an [`Integer`], if the denominator is 1.
    pub fn as_integer(&self) -> Option<&Integer> {
        self.is_integer().then_some(&self.num)
    }

    /// Is this 0?
    pub fn is_zero(&self) -> bool {
        self.num.is_zero()
    }

    /// Is this 1?
    pub fn is_one(&self) -> bool {
        self.num.is_one() && self.den.is_one()
    }

    /// Is this less than 0?
    pub fn is_negative(&self) -> bool {
        self.num.is_negative()
    }

    /// Is this greater than 0?
    pub fn is_positive(&self) -> bool {
        self.num.is_positive()
    }

    /// -1, 0 or 1, according to the sign.
    pub fn signum(&self) -> i32 {
        self.num.signum()
    }

    /// The absolute value.
    pub fn abs(&self) -> Rational {
        Rational {
            num: self.num.abs(),
            den: self.den.clone(),
        }
    }

    /// `1/self`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `self` is 0.
    pub fn recip(&self) -> Result<Rational, NumError> {
        NumError::check_division(false, self.is_zero())?; // 1/self
        // Swapping keeps lowest terms; only the sign must move to the top.
        Ok(if self.num.is_negative() {
            Rational {
                num: -&self.den,
                den: -&self.num,
            }
        } else {
            Rational {
                num: self.den.clone(),
                den: self.num.clone(),
            }
        })
    }

    /// `self / d`.
    ///
    /// There is no `/` operator, because division can fail.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `d` is 0, or
    /// [`NumError::Indeterminate`] if both are 0.
    pub fn checked_div(&self, d: &Rational) -> Result<Rational, NumError> {
        NumError::check_division(self.is_zero(), d.is_zero())?;
        Ok(mul(self, &d.recip()?))
    }

    /// `self` raised to the power `exp`. For a negative power use
    /// `x.recip()?.pow(n)`, or [`Number::pow`](crate::Number::pow), which
    /// takes any exponent.
    ///
    /// The result is in lowest terms without any reduction, because powers
    /// of coprime integers are coprime. As for [`Integer::pow`], there is no
    /// size limit here.
    ///
    /// # Errors
    ///
    /// [`NumError::Indeterminate`] for `0^0`, and [`NumError::Overflow`] as
    /// for [`Integer::pow`].
    pub fn pow(&self, exp: u64) -> Result<Rational, NumError> {
        Ok(Rational {
            num: self.num.pow(exp)?,
            den: self.den.pow(exp)?, // den >= 1, so never 0^0
        })
    }

    /// The greatest integer `<= self`, like `Floor`.
    pub fn floor(&self) -> Integer {
        self.num
            .div_floor(&self.den)
            .expect("denominator is positive")
    }

    /// The least integer `>= self`, like `Ceiling`.
    pub fn ceil(&self) -> Integer {
        -(-&self.num)
            .div_floor(&self.den)
            .expect("denominator is positive")
    }

    /// The nearest integer, with ties going to the **even** neighbour, like
    /// `Round`: `Round[5/2] == 2`, `Round[7/2] == 4`, `Round[-5/2] == -2`.
    pub fn round(&self) -> Integer {
        let (q, r) = self
            .num
            .div_rem_floor(&self.den)
            .expect("denominator is positive");
        // self = q + r/den with 0 <= r < den: compare r/den with 1/2.
        match (&r + &r).cmp(&self.den) {
            Ordering::Less => q,
            Ordering::Greater => q + Integer::ONE,
            Ordering::Equal if q.is_even() => q,
            Ordering::Equal => q + Integer::ONE,
        }
    }
}

/// `x / g`, skipping the division when `g` is 1 (the common case).
fn div_by(x: Integer, g: &Integer) -> Integer {
    if g.is_one() { x } else { x.div_exact(g) }
}

impl Default for Rational {
    fn default() -> Self {
        Rational::ZERO
    }
}

impl fmt::Display for Rational {
    /// `num/den`, or just `num` when the denominator is 1, as in `InputForm`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_integer() {
            fmt::Display::fmt(&self.num, f)
        } else {
            f.pad(&format!("{}/{}", self.num, self.den))
        }
    }
}

impl fmt::Debug for Rational {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rational({}/{})", self.num, self.den)
    }
}

impl Ord for Rational {
    fn cmp(&self, other: &Self) -> Ordering {
        // Different signs decide without any multiplication.
        match self.signum().cmp(&other.signum()) {
            Ordering::Equal => {}
            unequal => return unequal,
        }
        if self.den == other.den {
            return self.num.cmp(&other.num);
        }
        // Denominators are positive, so cross-multiplying keeps the order.
        (&self.num * &other.den).cmp(&(&other.num * &self.den))
    }
}

impl PartialOrd for Rational {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// --- Conversions -----------------------------------------------------------

impl From<Integer> for Rational {
    fn from(n: Integer) -> Self {
        Rational {
            num: n,
            den: Integer::ONE,
        }
    }
}

macro_rules! from_primitive {
    ($($t:ty),*) => {$(
        impl From<$t> for Rational {
            fn from(n: $t) -> Self {
                Rational::from(Integer::from(n))
            }
        }
    )*};
}
from_primitive!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize
);

// --- Arithmetic ------------------------------------------------------------
//
// Addition and multiplication cancel common factors *before* multiplying
// (Knuth, TAOCP vol. 2, 4.5.1), so intermediate numbers stay as small as
// possible and the result needs at most one small gcd to be in lowest terms.

/// `a + n/d`, where `n/d` is in lowest terms with `d > 0`.
fn add_parts(a: &Rational, n: &Integer, d: &Integer) -> Rational {
    if a.den.is_one() && d.is_one() {
        return Rational::from(&a.num + n);
    }
    let g = a.den.gcd(d);
    if g.is_one() {
        // Coprime denominators: (a.num*d + n*a.den) / (a.den*d) is already
        // in lowest terms.
        return Rational {
            num: &a.num * d + n * &a.den,
            den: &a.den * d,
        };
    }
    let a_den_g = a.den.div_exact(&g);
    let t = &a.num * &d.div_exact(&g) + n * &a_den_g;
    // Any common factor of t and the denominator a.den/g * d divides g.
    let g2 = t.gcd(&g);
    Rational {
        num: div_by(t, &g2),
        den: a_den_g * div_by(d.clone(), &g2),
    }
}

fn add(a: &Rational, b: &Rational) -> Rational {
    add_parts(a, &b.num, &b.den)
}

fn sub(a: &Rational, b: &Rational) -> Rational {
    add_parts(a, &-&b.num, &b.den)
}

fn mul(a: &Rational, b: &Rational) -> Rational {
    if a.den.is_one() && b.den.is_one() {
        return Rational::from(&a.num * &b.num);
    }
    // Cancel across: a.num with b.den, and b.num with a.den. Both inputs
    // are in lowest terms, so the product then is too.
    let g1 = a.num.gcd(&b.den);
    let g2 = b.num.gcd(&a.den);
    Rational {
        num: div_by(a.num.clone(), &g1) * div_by(b.num.clone(), &g2),
        den: div_by(a.den.clone(), &g2) * div_by(b.den.clone(), &g1),
    }
}

/// Implements an operator for every combination of owned and borrowed
/// operands, plus its assigning form, all through one function on references.
macro_rules! binop {
    ($Trait:ident, $method:ident, $AssignTrait:ident, $assign:ident, $f:ident) => {
        impl $Trait<&Rational> for &Rational {
            type Output = Rational;
            fn $method(self, rhs: &Rational) -> Rational {
                $f(self, rhs)
            }
        }
        impl $Trait<Rational> for &Rational {
            type Output = Rational;
            fn $method(self, rhs: Rational) -> Rational {
                $f(self, &rhs)
            }
        }
        impl $Trait<&Rational> for Rational {
            type Output = Rational;
            fn $method(self, rhs: &Rational) -> Rational {
                $f(&self, rhs)
            }
        }
        impl $Trait<Rational> for Rational {
            type Output = Rational;
            fn $method(self, rhs: Rational) -> Rational {
                $f(&self, &rhs)
            }
        }
        impl $AssignTrait<&Rational> for Rational {
            fn $assign(&mut self, rhs: &Rational) {
                *self = $f(self, rhs);
            }
        }
        impl $AssignTrait<Rational> for Rational {
            fn $assign(&mut self, rhs: Rational) {
                *self = $f(self, &rhs);
            }
        }
    };
}
binop!(Add, add, AddAssign, add_assign, add);
binop!(Sub, sub, SubAssign, sub_assign, sub);
binop!(Mul, mul, MulAssign, mul_assign, mul);

impl Neg for &Rational {
    type Output = Rational;
    fn neg(self) -> Rational {
        Rational {
            num: -&self.num,
            den: self.den.clone(),
        }
    }
}

impl Neg for Rational {
    type Output = Rational;
    fn neg(self) -> Rational {
        Rational {
            num: -self.num,
            den: self.den,
        }
    }
}

#[cfg(test)]
mod tests;
