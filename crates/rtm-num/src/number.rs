// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Any number, with arithmetic across the number types.

use core::cmp::Ordering;
use core::fmt;
use core::ops::Neg;
use core::str::FromStr;
use std::borrow::Cow;

use crate::error::{NumError, ParseNumberError};
use crate::integer::Integer;
use crate::rational::Rational;
use crate::real::{self, Op, Precision, Real};

/// A number of any type, as stored in an expression: an [`Integer`], a
/// [`Rational`], a [`Real`] or a complex number whose parts are any of
/// these (RFC 0001, "Complex numbers").
///
/// Arithmetic works across types. Exact results always take the simplest
/// type that holds them: `1/2 + 1/2` is the `Integer` 1, never the fraction
/// `1/1`, which enforces RFC 0001's rule that an expression never holds a
/// rational with denominator 1. An operation with a real gives a real (see
/// [`checked_add`](Self::checked_add)). The variants are private so the rule
/// cannot be bypassed; read a value with [`as_integer`](Self::as_integer),
/// [`as_rational`](Self::as_rational), [`as_real`](Self::as_real), and
/// [`re`](Self::re) and [`im`](Self::im) for complex numbers.
///
/// Complex numbers follow Mathematica's normal form: an exact 0 imaginary
/// part gives a real number (`(1 + 2 I) + (1 - 2 I)` is the integer 2); a
/// machine part makes both parts machine reals; otherwise each part keeps
/// its own type (`1 + 2.`30 I` keeps the exact 1). See
/// [`complex`](Self::complex).
///
/// Each value therefore has one representation, so the derived `==` and
/// `Hash` compare structure: `1`, `1.` and ``1.`30`` are three different
/// numbers. [`Ord`] is RFC 0001's order: by value, and for equal values
/// exact numbers first, then machine reals, then big reals by precision;
/// complex numbers by real part, then imaginary part, a real number having
/// an exact 0 imaginary part.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Number(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    Integer(Integer),
    /// Only fractions whose denominator is greater than 1.
    Rational(Rational),
    Real(Real),
    /// A complex number with two machine parts, stored inline.
    MachineComplex(complex::MachineParts),
    /// Any other complex number: exact or big-real parts, the imaginary
    /// part never an exact 0.
    Complex(Box<complex::Parts>),
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<Number>() == 32);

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
            _ => None,
        }
    }

    /// The value, if it is a fraction that is not a whole number.
    pub fn as_rational(&self) -> Option<&Rational> {
        match &self.0 {
            Repr::Rational(r) => Some(r),
            _ => None,
        }
    }

    /// The value, if it is a real.
    pub fn as_real(&self) -> Option<&Real> {
        match &self.0 {
            Repr::Real(x) => Some(x),
            _ => None,
        }
    }

    /// The complex number `re + im I`, as `Complex[re, im]` in
    /// Mathematica, in normal form (see the type documentation):
    /// `Complex[1, 0]` is the integer 1, `Complex[1, 2.]` is
    /// `1. + 2. I`. The parts may themselves be complex, as in Mathematica,
    /// where `Complex[1, I]` is `1 + I I == 0`.
    ///
    /// # Errors
    ///
    /// Only for complex parts, whose combination is arithmetic: as for
    /// [`checked_add`](Self::checked_add).
    pub fn complex(re: Number, im: Number) -> Result<Number, NumError> {
        if !re.is_complex() && !im.is_complex() {
            return Ok(complex::from_parts(re, im));
        }
        // re + im I = (Re re - Im im) + (Im re + Re im) I.
        let (rr, ri) = complex::parts(&re);
        let (ir, ii) = complex::parts(&im);
        Ok(complex::from_parts(
            rr.checked_sub(&ii)?,
            ri.checked_add(&ir)?,
        ))
    }

    /// The imaginary unit `I`.
    pub fn i() -> Number {
        complex::from_parts(Number::ZERO, Number::ONE)
    }

    /// Is this a complex number (with an imaginary part that is not an
    /// exact 0)?
    pub fn is_complex(&self) -> bool {
        matches!(self.0, Repr::MachineComplex(_) | Repr::Complex(_))
    }

    /// The real part, like `Re`: the number itself for a real number.
    pub fn re(&self) -> Number {
        complex::parts(self).0.into_owned()
    }

    /// The imaginary part, like `Im`: an exact 0 for a real number
    /// (`Im[1.5] == 0`, as in Mathematica).
    pub fn im(&self) -> Number {
        complex::parts(self).1.into_owned()
    }

    /// The complex conjugate, like `Conjugate`: the number itself for a
    /// real number.
    pub fn conjugate(&self) -> Number {
        if !self.is_complex() {
            return self.clone();
        }
        let (re, im) = complex::parts(self);
        complex::from_parts(re.into_owned(), -&*im)
    }

    /// Is this an exact number (an integer, a fraction, or a complex number
    /// with exact parts)?
    ///
    /// Identities need it: in Mathematica `x + 0` is `x`, but `x + 0.` and
    /// `1. x` stay as they are. Test `n.is_exact() && n.is_zero()`.
    pub fn is_exact(&self) -> bool {
        match &self.0 {
            Repr::Integer(_) | Repr::Rational(_) => true,
            Repr::Real(_) | Repr::MachineComplex(_) => false,
            Repr::Complex(_) => {
                let (re, im) = complex::parts(self);
                re.is_exact() && im.is_exact()
            }
        }
    }

    /// Is this a machine number: a machine real, or a complex number with
    /// machine parts?
    #[inline]
    pub fn is_machine(&self) -> bool {
        match &self.0 {
            Repr::Real(x) => x.is_machine(),
            Repr::MachineComplex(_) => true,
            _ => false,
        }
    }

    /// This number at machine precision, each part of a complex number on
    /// its own: what Mathematica's `N` gives. Values beyond the `f64` range
    /// are big reals with 53 bits, as elsewhere.
    ///
    /// ```
    /// use rtm_num::{Number, Rational};
    ///
    /// let third = Number::from(Rational::new(1.into(), 3.into()).unwrap());
    /// assert_eq!(third.to_machine().to_string(), "0.3333333333333333");
    /// assert!(third.to_machine().is_machine());
    /// ```
    pub fn to_machine(&self) -> Number {
        elementary::to_machine(self)
    }

    /// The precision of an inexact number, the lower of its parts' for a
    /// complex one (machine below any big real); `None` for an exact one.
    pub fn precision(&self) -> Option<Precision> {
        if self.is_exact() {
            return None;
        }
        if self.is_machine() {
            return Some(Precision::Machine);
        }
        let part = |x: Number| x.as_real().map(Real::precision);
        match (part(self.re()), part(self.im())) {
            (Some(Precision::Machine), _) | (_, Some(Precision::Machine)) => {
                Some(Precision::Machine)
            }
            (Some(a), Some(b)) => Some(if a.bits() <= b.bits() { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    /// This number as Mathematica's `N[x, p]` gives it: an exact number
    /// rounded to `precision`, an inexact one lowered to it but never
    /// raised, so that a machine number stays one. Each part of a complex
    /// number on its own.
    ///
    /// ```
    /// use rtm_num::{Number, Precision, Rational};
    ///
    /// let p = Precision::from_digits(30.0).unwrap();
    /// let third = Number::from(Rational::new(1.into(), 3.into()).unwrap());
    /// assert_eq!(third.approximate(p).to_string(), "0.3333333333333333333333333333335`30.");
    /// let half: Number = "0.5".parse().unwrap();
    /// assert!(half.approximate(p).is_machine());
    /// ```
    pub fn approximate(&self, precision: Precision) -> Number {
        if precision == Precision::Machine {
            return self.to_machine();
        }
        if self.is_complex() {
            return complex::from_parts(
                self.re().approximate(precision),
                self.im().approximate(precision),
            );
        }
        match &self.0 {
            Repr::Integer(_) | Repr::Rational(_) => {
                Number::from(Real::from_rational(&self.rational(), precision))
            }
            Repr::Real(x) => match x.precision() {
                Precision::Bits(bits) if precision.bits() < bits.get() => {
                    Number::from(x.to_precision(precision))
                }
                _ => self.clone(),
            },
            Repr::MachineComplex(_) | Repr::Complex(_) => unreachable!("complex above"),
        }
    }

    /// The exact value as a fraction, borrowed when it already is one.
    fn exact(&self) -> Option<Cow<'_, Rational>> {
        match &self.0 {
            Repr::Integer(n) => Some(Cow::Owned(Rational::from(n.clone()))),
            Repr::Rational(r) => Some(Cow::Borrowed(r)),
            Repr::Real(_) | Repr::MachineComplex(_) | Repr::Complex(_) => None,
        }
    }

    /// [`exact`](Self::exact) for a number known to be exact.
    fn rational(&self) -> Cow<'_, Rational> {
        self.exact().expect("an exact number")
    }

    /// Is the value 0? True for `0`, `0.`, ``0.`30`` and `0. + 0. I`;
    /// see [`is_exact`](Self::is_exact).
    pub fn is_zero(&self) -> bool {
        match self.signum() {
            Some(s) => s == 0,
            None => complex::is_zero(self),
        }
    }

    /// Is the value 1? True for `1`, `1.`, ``1.`30`` and `1. + 0. I`; see
    /// [`is_exact`](Self::is_exact).
    pub fn is_one(&self) -> bool {
        match &self.0 {
            Repr::Integer(n) => n.is_one(),
            Repr::Rational(_) => false,
            Repr::Real(x) => real::cmp_exact(x, &Rational::from(Integer::ONE)).is_eq(),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::is_one(self),
        }
    }

    /// Is this the exact number -1?
    fn is_minus_one(&self) -> bool {
        matches!(&self.0, Repr::Integer(n) if n.to_i64() == Some(-1))
    }

    /// Is this a real number less than 0? A complex number is neither
    /// negative nor positive, as in Mathematica (`Negative[-1 + 0. I]` is
    /// `False`).
    pub fn is_negative(&self) -> bool {
        self.signum() == Some(-1)
    }

    /// Is this a real number greater than 0? See
    /// [`is_negative`](Self::is_negative).
    pub fn is_positive(&self) -> bool {
        self.signum() == Some(1)
    }

    /// -1, 0 or 1, according to the sign of a real number; `None` for a
    /// complex number, whose sign `z/|z|` is none of these.
    pub fn signum(&self) -> Option<i32> {
        match &self.0 {
            Repr::Integer(n) => Some(n.signum()),
            Repr::Rational(r) => Some(r.signum()),
            Repr::Real(x) => Some(x.signum()),
            Repr::MachineComplex(_) | Repr::Complex(_) => None,
        }
    }

    /// The absolute value, like `Abs`.
    ///
    /// For a complex number with exact parts it is exact when it is
    /// rational (`|3 + 4 I| == 5`) and `Ok(None)` when it is not
    /// (`|1 + I|` is `Sqrt[2]`, which the evaluator keeps symbolic); with
    /// inexact parts it is a real, correctly rounded like every other
    /// operation. A real number's absolute value always exists.
    ///
    /// # Errors
    ///
    /// For complex numbers only: as for [`checked_add`](Self::checked_add).
    pub fn abs(&self) -> Result<Option<Number>, NumError> {
        Ok(Some(match &self.0 {
            Repr::Integer(n) => Number::from(n.abs()),
            Repr::Rational(r) => Number(Repr::Rational(r.abs())),
            Repr::Real(x) => Number::from(x.abs()),
            Repr::MachineComplex(_) | Repr::Complex(_) => return complex::abs(self),
        }))
    }

    /// The greatest integer `<= self`, like `Floor`. For a complex number,
    /// the floor of each part: `Floor[1.5 + 2.5 I] == 1 + 2 I`.
    ///
    /// # Errors
    ///
    /// None for exact numbers; see [`Real::floor`].
    pub fn floor(&self) -> Result<Number, NumError> {
        match &self.0 {
            Repr::Integer(_) => Ok(self.clone()),
            Repr::Rational(r) => Ok(Number::from(r.floor())),
            Repr::Real(x) => x.floor().map(Number::from),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::to_gaussian(self, Number::floor),
        }
    }

    /// The least integer `>= self`, like `Ceiling`; for a complex number,
    /// of each part. See [`floor`](Self::floor).
    ///
    /// # Errors
    ///
    /// None for exact numbers; see [`Real::ceil`].
    pub fn ceil(&self) -> Result<Number, NumError> {
        match &self.0 {
            Repr::Integer(_) => Ok(self.clone()),
            Repr::Rational(r) => Ok(Number::from(r.ceil())),
            Repr::Real(x) => x.ceil().map(Number::from),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::to_gaussian(self, Number::ceil),
        }
    }

    /// The nearest integer, ties to even, like `Round`; for a complex
    /// number, of each part (`Round[2.5 + 3.5 I] == 2 + 4 I`).
    ///
    /// # Errors
    ///
    /// None for exact numbers; see [`Real::round`].
    pub fn round(&self) -> Result<Number, NumError> {
        match &self.0 {
            Repr::Integer(_) => Ok(self.clone()),
            Repr::Rational(r) => Ok(Number::from(r.round())),
            Repr::Real(x) => x.round().map(Number::from),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::to_gaussian(self, Number::round),
        }
    }

    /// `self + other`.
    ///
    /// With a real operand the result is a real, with the precision rules
    /// of [`Real`]. Mixed with an exact number, a machine real first turns
    /// the exact number into a machine real, as Mathematica does
    /// (`1.5 + 1/3 == 1.8333333333333333`); a big real gives the exact
    /// result correctly rounded at its own precision, since an exact number
    /// has no error.
    ///
    /// Complex numbers add part by part with the same rules:
    /// `(1 + 2 I) + 1.`30` is `2.`30 + 2 I`, its imaginary part still
    /// exact. Products and quotients follow the same idea: a machine part
    /// makes every part a machine real and the standard formulas run on
    /// `f64`s; otherwise each part of the result is exact if every number it
    /// is computed from is exact, and else the exact value correctly
    /// rounded to the lowest precision among the big reals it is computed
    /// from.
    ///
    /// # Errors
    ///
    /// [`NumError::Overflow`] or [`NumError::Underflow`] if a big real
    /// result lies beyond the exponent range of big reals. Exact arithmetic
    /// never fails.
    pub fn checked_add(&self, other: &Number) -> Result<Number, NumError> {
        arithmetic(self, other, Op::Add)
    }

    /// `self - other`. See [`checked_add`](Self::checked_add).
    ///
    /// # Errors
    ///
    /// As for [`checked_add`](Self::checked_add).
    pub fn checked_sub(&self, other: &Number) -> Result<Number, NumError> {
        arithmetic(self, other, Op::Sub)
    }

    /// `self * other`. See [`checked_add`](Self::checked_add). An exact 0
    /// times a big real is a big zero (Mathematica gives the exact 0).
    ///
    /// # Errors
    ///
    /// As for [`checked_add`](Self::checked_add).
    pub fn checked_mul(&self, other: &Number) -> Result<Number, NumError> {
        arithmetic(self, other, Op::Mul)
    }

    /// `1/self`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `self` is 0; for reals, as for
    /// [`checked_add`](Self::checked_add).
    pub fn recip(&self) -> Result<Number, NumError> {
        Number::ONE.checked_div(self)
    }

    /// `self / d`. See [`checked_add`](Self::checked_add).
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `d` is 0, or
    /// [`NumError::Indeterminate`] if both are 0; for reals, as for
    /// [`checked_add`](Self::checked_add).
    pub fn checked_div(&self, d: &Number) -> Result<Number, NumError> {
        arithmetic(self, d, Op::Div)
    }

    /// `self` raised to the power `exp`.
    ///
    /// - `Ok(Some(x))`: the result. Exact powers are exact: `4^(1/2) == 2`,
    ///   `(4/9)^(-3/2) == 27/8`, `(-1)^(10^30) == 1`, `(1 + I)^10 == 32 I`.
    ///   A real base with an exact exponent gives a correctly rounded real;
    ///   see [`Real::pow`].
    /// - **Square roots** `z^(p/2)` of negative and complex numbers are the
    ///   principal value, as in Mathematica: `(-4)^(1/2) == 2 I`,
    ///   `(3 + 4 I)^(3/2) == 2 + 11 I`, `(-4.)^(1/2) == 0. + 2. I`.
    /// - Complex numbers with big-real parts give each part correctly
    ///   rounded; with machine parts, the standard formulas (repeated
    ///   squaring with the machine product, the textbook square root), built
    ///   only from IEEE operations so that every platform gives the same
    ///   digits. `z^0` keeps the type of `z`: `(1. + 1. I)^0 == 1. + 0. I`.
    /// - `Ok(None)`: no number here, so the expression should stay
    ///   symbolic:
    ///   - an exact power that is not rational or Gaussian rational:
    ///     `2^(1/2)`, `(-2)^(1/2)`, `I^(1/2)`, `(1 + I)^(1/2)`, and roots of
    ///     higher degree of negative numbers (`(-8)^(1/3)`, and
    ///     `(-4)^(1/4)` too, whose principal root `1 + I` Mathematica does
    ///     not give either). A complex base has its principal root when it
    ///     is a Gaussian rational: `(2 + 11 I)^(1/3) == 2 + I`. Taking out
    ///     perfect-power factors (`12^(1/2) == 2*3^(1/2)`) is left to the
    ///     evaluator, with [`Integer::partial_factors`];
    ///   - an inexact base whose root of degree 3 or more is not real, such
    ///     as `(-8.)^(1/3)`;
    ///   - any **real or complex exponent**, such as `2^0.5` or `2^I`: they
    ///     need `Exp` and `Log`, which come with the elementary functions of
    ///     Phase 3. Only `0^z` (0 for `Re z > 0`, with exact numbers) and
    ///     `1^z == 1` have values before that.
    ///
    /// There is no size limit on exact results; see [`Integer::pow`].
    ///
    /// # Errors
    ///
    /// - [`NumError::Indeterminate`] for `0^0` of any type, and `0^z` with
    ///   `Re z == 0` (`0^I`).
    /// - [`NumError::DivisionByZero`] for a negative power of 0, such as
    ///   `0^-1`, `0.^(-1/2)` or `0^(-1 + I)`.
    /// - [`NumError::Overflow`] if an exact result could not fit in memory at
    ///   all, such as `2^(2^70)`, or a big real result is beyond the range
    ///   of big reals; [`NumError::Underflow`] for the latter below it.
    pub fn pow(&self, exp: &Number) -> Result<Option<Number>, NumError> {
        if elementary::takes(self, exp) {
            return elementary::pow(self, exp);
        }
        if self.is_complex() || exp.is_complex() {
            return complex::pow(self, exp);
        }
        // The principal square root of a negative number is imaginary.
        if self.is_negative()
            && let Repr::Rational(e) = &exp.0
            && e.denom().to_u64() == Some(2)
        {
            return complex::negative_half_pow(self, e);
        }
        let exp_sign = exp.signum().expect("real exponent");
        NumError::check_power(self.is_zero(), exp_sign.cmp(&0))?;
        match (&self.0, &exp.0) {
            (_, Repr::Real(_)) => Ok(None),
            (Repr::Real(x), _) => Ok(x.pow(&exp.rational())?.map(Number::from)),
            (_, Repr::Integer(e)) => self.pow_integer(e).map(Some),
            (_, Repr::Rational(e)) => self.pow_fraction(e),
            (_, Repr::MachineComplex(_) | Repr::Complex(_)) => unreachable!("handled above"),
        }
    }

    /// `self^e` for an exact `self` and an integer `e`, already checked by
    /// `check_power`.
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
            Repr::Real(_) | Repr::MachineComplex(_) | Repr::Complex(_) => {
                unreachable!("exact real base")
            }
        })
    }

    /// `self^(p/q)` for an exact `self` and a fraction with `q > 1`, already
    /// checked by `check_power`.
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
            Repr::Real(x) => fmt::Display::fmt(x, f),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::fmt(self, f),
        }
    }
}

impl fmt::Debug for Number {
    /// The inner value's debug form: `Integer(5)`, `Rational(1/3)`,
    /// `Real(1.5)` or `Complex(Integer(1), Integer(2))`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Integer(n) => fmt::Debug::fmt(n, f),
            Repr::Rational(r) => fmt::Debug::fmt(r, f),
            Repr::Real(x) => fmt::Debug::fmt(x, f),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::debug(self, f),
        }
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.is_complex() || other.is_complex() {
            return complex::cmp(self, other);
        }
        match (&self.0, &other.0) {
            (Repr::Integer(a), Repr::Integer(b)) => a.cmp(b),
            (Repr::Real(x), Repr::Real(y)) => x.cmp(y),
            // Equal values: the exact number first.
            (Repr::Real(x), _) => real::cmp_exact(x, &other.rational()).then(Ordering::Greater),
            (_, Repr::Real(y)) => real::cmp_exact(y, &self.rational())
                .reverse()
                .then(Ordering::Less),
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

impl From<Real> for Number {
    fn from(x: Real) -> Self {
        Number(Repr::Real(x))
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

/// `a op b`. Two integers use integer arithmetic directly, two exact numbers
/// use fractions (and `From<Rational>` turns a whole result back into an
/// Integer), and anything with a real goes to the real arithmetic.
fn arithmetic(a: &Number, b: &Number, op: Op) -> Result<Number, NumError> {
    if a.is_complex() || b.is_complex() {
        return complex::arithmetic(a, b, op);
    }
    match (&a.0, &b.0) {
        (Repr::Real(x), Repr::Real(y)) => match op {
            Op::Add => x.checked_add(y),
            Op::Sub => x.checked_sub(y),
            Op::Mul => x.checked_mul(y),
            Op::Div => x.checked_div(y),
        }
        .map(Number::from),
        (Repr::Real(x), _) => real::exact_op(x, &b.rational(), op, true).map(Number::from),
        (_, Repr::Real(y)) => real::exact_op(y, &a.rational(), op, false).map(Number::from),
        (Repr::Integer(x), Repr::Integer(y)) => Ok(match op {
            Op::Add => Number::from(x + y),
            Op::Sub => Number::from(x - y),
            Op::Mul => Number::from(x * y),
            Op::Div => Number::from(Rational::new(x.clone(), y.clone())?),
        }),
        _ => {
            let (x, y) = (a.rational(), b.rational());
            Ok(Number::from(match op {
                Op::Add => &*x + &*y,
                Op::Sub => &*x - &*y,
                Op::Mul => &*x * &*y,
                Op::Div => x.checked_div(&y)?,
            }))
        }
    }
}

impl Neg for &Number {
    type Output = Number;
    fn neg(self) -> Number {
        match &self.0 {
            Repr::Integer(n) => Number(Repr::Integer(-n)),
            Repr::Rational(r) => Number(Repr::Rational(-r)),
            Repr::Real(x) => Number(Repr::Real(-x)),
            Repr::MachineComplex(_) | Repr::Complex(_) => complex::neg(self),
        }
    }
}

impl Neg for Number {
    type Output = Number;
    fn neg(self) -> Number {
        -&self
    }
}

// --- Reading ---------------------------------------------------------------

impl FromStr for Number {
    type Err = ParseNumberError;

    /// Reads a number literal as Mathematica does:
    ///
    /// ```text
    /// [sign] [base^^] digits [. digits] [` [precision]] [*^ [sign] exponent]
    /// ```
    ///
    /// With a point or a precision mark the literal is a [`Real`]; see
    /// [`Real::from_str_radix`]. Otherwise it is exact, `digits *
    /// base^exponent`: `15*^3` is `15000`, `15*^-3` is `3/200`, and
    /// `16^^ff*^2` is `65280`. The base is written in decimal, 2 to 36.
    /// Fractions such as `1/3` are expressions, not literals.
    ///
    /// Exact literals have no size limit; `1*^(10^12)` asks for a
    /// trillion-digit integer. Limits are the evaluator's job.
    ///
    /// # Errors
    ///
    /// As for [`Real::from_str_radix`]; also
    /// [`ParseNumberError::InvalidRadix`] for a bad base, and
    /// [`ParseNumberError::OutOfRange`] for an exact literal whose exponent
    /// is beyond `u64`.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (negative, rest) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s.strip_prefix('+').unwrap_or(s)),
        };
        // Byte searches: `split_once` with a two-character pattern builds a
        // substring searcher, which costs more than the rest of a short
        // literal (rtm-lang's benchmarks).
        let (radix, body) = match split_pair(rest, *b"^^") {
            Some((base, body)) => {
                ParseNumberError::check_digits(base, 10)?;
                let radix = base.parse().unwrap_or(u32::MAX);
                ParseNumberError::check_radix(radix)?;
                (radix, body)
            }
            None => (10, rest),
        };
        if body.starts_with(['+', '-']) {
            return Err(ParseNumberError::InvalidDigit); // as in 16^^-ff
        }
        if body.contains(['.', '`']) {
            if !negative {
                return Real::from_str_radix(body, radix).map(Number::from);
            }
            return Real::from_str_radix(&format!("-{body}"), radix).map(Number::from);
        }
        let (digits, exponent) = match split_pair(body, *b"*^") {
            Some((d, e)) => (d, Some(e)),
            None => (body, None),
        };
        ParseNumberError::check_digits(digits, radix)?;
        let n = Integer::from_str_radix(digits, radix)?;
        let n = if negative { -n } else { n };
        let Some(exponent) = exponent else {
            return Ok(Number::from(n));
        };
        let magnitude = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        ParseNumberError::check_digits(magnitude, 10)?;
        if n.is_zero() {
            return Ok(Number::ZERO);
        }
        let power = magnitude
            .parse()
            .ok()
            .and_then(|e| Integer::from(radix).pow(e).ok())
            .ok_or(ParseNumberError::OutOfRange)?;
        Ok(if exponent.starts_with('-') {
            Number::from(Rational::new(n, power).expect("nonzero power"))
        } else {
            Number::from(n * power)
        })
    }
}

/// `s` split around the first occurrence of `pair`.
fn split_pair(s: &str, pair: [u8; 2]) -> Option<(&str, &str)> {
    let i = s.as_bytes().windows(2).position(|w| w == pair)?;
    // Both bytes are ASCII, so `i` and `i + 2` are character boundaries.
    Some((&s[..i], &s[i + 2..]))
}

mod complex;
mod elementary;

#[cfg(test)]
mod tests;
