// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Prime fields `Z/pZ` for modular algorithms.
//!
//! Large exact computations (linear systems, polynomial GCDs, rational
//! function reconstruction) can be run modulo machine-sized primes, where
//! every number fits in one word, and the exact result recovered afterwards
//! from several primes. A [`PrimeField`] holds the prime; its elements are
//! [`Zp`] values, and every operation goes through the field:
//!
//! ```
//! use rtm_num::{Integer, PrimeField};
//!
//! let f = PrimeField::new(7).unwrap();
//! let (a, b) = (f.reduce_u64(3), f.reduce_u64(5));
//! assert_eq!(f.to_u64(f.add(a, b)), 1); // 3 + 5 = 8 = 1 (mod 7)
//! assert_eq!(f.to_u64(f.checked_div(a, b).unwrap()), 2); // 3/5 = 2, as 2*5 = 10 = 3
//! ```
//!
//! An element does not record its field, so it stays one machine word in
//! vectors and matrices. Passing an element to a field it does not belong
//! to is not detected: it gives meaningless values, or an arithmetic
//! overflow panic in debug builds.
//!
//! Elements are not numbers in the sense of [`Number`](crate::Number): they
//! never mix with integers, rationals or reals in arithmetic, as Mathematica's
//! `FiniteFieldElement` is not `NumberQ`. Exact numbers enter a field through
//! [`PrimeField::reduce`] and [`PrimeField::reduce_rational`].

use crate::error::{ModulusError, NumError};
use crate::{Integer, Rational};

#[cfg(test)]
mod tests;

/// The field of integers modulo a prime `p`, for primes below `2^63`.
///
/// The bound keeps every element and every sum of two elements inside a
/// machine word.
///
/// For odd primes, elements are stored in Montgomery form (`a` as
/// `a 2^64 mod p`), where a product costs two machine multiplications instead
/// of a 128-bit division: four to seven times faster. Values go in and out
/// through the field, so the stored form never shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrimeField {
    /// The prime, below `2^63`.
    p: u64,
    /// Montgomery arithmetic modulo `p`; `None` for `p = 2`, which is even,
    /// and where elements are stored as they are.
    mont: Option<Montgomery>,
}

/// An element of a [`PrimeField`].
///
/// Its stored form is private: read its value with [`PrimeField::to_u64`].
/// Equality and hashing compare stored forms, which is meaningful only
/// between elements of the same field; `Debug` shows the stored form too.
/// There is no order: fields have none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Zp(u64);

impl Zp {
    /// Whether this is the field's 0, the same in every field.
    #[inline]
    pub fn is_zero(self) -> bool {
        self.0 == 0
    }
}

impl PrimeField {
    /// The field of integers modulo `p`.
    ///
    /// # Errors
    ///
    /// [`ModulusError::TooLarge`] if `p >= 2^63`, else
    /// [`ModulusError::NotPrime`] if `p` is not a prime.
    pub fn new(p: u64) -> Result<PrimeField, ModulusError> {
        if p >= 1 << 63 {
            Err(ModulusError::TooLarge)
        } else if !is_prime(p) {
            Err(ModulusError::NotPrime)
        } else {
            Ok(PrimeField::of_prime(p))
        }
    }

    /// The field of a known prime `p < 2^63`.
    fn of_prime(p: u64) -> PrimeField {
        PrimeField {
            p,
            mont: (p != 2).then(|| Montgomery::new(p)),
        }
    }

    /// The fields of the primes below `2^63`, largest prime first:
    /// `2^63 - 25`, `2^63 - 165`, `2^63 - 259`, ... The same sequence on every
    /// run and platform, so modular algorithms that use it are reproducible.
    ///
    /// Each step tests about 22 odd numbers on average.
    pub fn largest() -> impl Iterator<Item = PrimeField> {
        (2..1u64 << 63)
            .rev()
            .filter(|&n| is_prime(n))
            .map(PrimeField::of_prime)
    }

    /// The prime `p`.
    #[inline]
    pub fn modulus(&self) -> u64 {
        self.p
    }

    /// The element 0.
    #[inline]
    pub fn zero(&self) -> Zp {
        Zp(0)
    }

    /// The element 1.
    #[inline]
    pub fn one(&self) -> Zp {
        self.reduce_u64(1)
    }

    /// Whether `a` is the element 1.
    #[inline]
    pub fn is_one(&self, a: Zp) -> bool {
        a == self.one()
    }

    /// `n mod p`.
    #[inline]
    pub fn reduce_u64(&self, n: u64) -> Zp {
        Zp(match &self.mont {
            Some(m) => m.enter(n),
            None => n & 1,
        })
    }

    /// `n mod p`; negative `n` give `p - (|n| mod p)`, like `Mod[n, p]`.
    #[inline]
    pub fn reduce_i64(&self, n: i64) -> Zp {
        // p < 2^63 fits in an i64, and rem_euclid is never negative.
        self.reduce_u64(n.rem_euclid(self.p as i64) as u64)
    }

    /// `n mod p`, like `Mod[n, p]`.
    pub fn reduce(&self, n: &Integer) -> Zp {
        match n.to_i64() {
            Some(n) => self.reduce_i64(n),
            None => {
                let r = n.rem_floor(&Integer::from(self.p)).expect("p is not 0");
                self.reduce_u64(r.to_u64().expect("0 <= r < p"))
            }
        }
    }

    /// The element `a/b` for `r = a/b`: `a` times the inverse of `b`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `p` divides the denominator, as for
    /// `1/7` modulo 7.
    pub fn reduce_rational(&self, r: &Rational) -> Result<Zp, NumError> {
        let num = self.reduce(r.numer());
        let den = self.reduce(r.denom());
        self.checked_div(num, den)
    }

    /// The value of `a`, in `0..p`.
    #[inline]
    pub fn to_u64(&self, a: Zp) -> u64 {
        match &self.mont {
            Some(m) => m.leave(a.0),
            None => a.0,
        }
    }

    /// The value of `a`, in `0..p`, as an [`Integer`].
    pub fn to_integer(&self, a: Zp) -> Integer {
        Integer::from(self.to_u64(a))
    }

    /// `a + b`.
    #[inline]
    pub fn add(&self, a: Zp, b: Zp) -> Zp {
        // Both are below 2^63, so the sum fits in a u64. Montgomery form is
        // linear, so sums and differences need no conversion.
        let s = a.0 + b.0;
        Zp(if s >= self.p { s - self.p } else { s })
    }

    /// `a - b`.
    #[inline]
    pub fn sub(&self, a: Zp, b: Zp) -> Zp {
        Zp(if a.0 >= b.0 {
            a.0 - b.0
        } else {
            a.0 + self.p - b.0
        })
    }

    /// `-a`.
    #[inline]
    pub fn neg(&self, a: Zp) -> Zp {
        Zp(if a.0 == 0 { 0 } else { self.p - a.0 })
    }

    /// `a * b`.
    #[inline]
    pub fn mul(&self, a: Zp, b: Zp) -> Zp {
        Zp(match &self.mont {
            Some(m) => m.mul(a.0, b.0),
            None => a.0 & b.0,
        })
    }

    /// `1/a`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `a` is 0.
    pub fn inv(&self, a: Zp) -> Result<Zp, NumError> {
        NumError::check_division(false, a.is_zero())?;
        // Extended Euclid on (p, a), tracking only a's coefficient t:
        // r_i = t_i a (mod p). Since p is prime and 0 < a < p, the last
        // nonzero remainder is 1. Every |t_i| is at most p, so i128 is ample.
        let (mut r0, mut r1) = (self.p, self.to_u64(a));
        let (mut t0, mut t1) = (0i128, 1i128);
        while r1 != 0 {
            let q = r0 / r1;
            (r0, r1) = (r1, r0 - q * r1);
            (t0, t1) = (t1, t0 - i128::from(q) * t1);
        }
        debug_assert_eq!(r0, 1, "p is prime");
        Ok(self.reduce_u64(t0.rem_euclid(i128::from(self.p)) as u64))
    }

    /// `a / b`.
    ///
    /// # Errors
    ///
    /// [`NumError::DivisionByZero`] if `b` is 0, or
    /// [`NumError::Indeterminate`] if both are 0.
    pub fn checked_div(&self, a: Zp, b: Zp) -> Result<Zp, NumError> {
        NumError::check_division(a.is_zero(), b.is_zero())?;
        Ok(self.mul(a, self.inv(b)?))
    }

    /// `a^n`, for any integer `n`. Negative powers are powers of the
    /// inverse.
    ///
    /// # Errors
    ///
    /// For `a = 0`: [`NumError::Indeterminate`] if `n = 0`, or
    /// [`NumError::DivisionByZero`] if `n < 0`. Mathematica gives
    /// `Indeterminate` for both; here the rule is the one every number type
    /// follows.
    pub fn pow(&self, a: Zp, n: &Integer) -> Result<Zp, NumError> {
        NumError::check_power(a.is_zero(), n.signum().cmp(&0))?;
        if a.is_zero() {
            return Ok(a);
        }
        // a^(p-1) = 1 for a != 0 (Fermat), so only n mod (p-1) matters, and
        // a negative n needs no inverse: a^-k = a^((-k) mod (p-1)).
        let e = n.rem_floor(&Integer::from(self.p - 1)).expect("p - 1 >= 1");
        let e = e.to_u64().expect("0 <= e < p - 1");
        Ok(match &self.mont {
            Some(m) => Zp(m.pow(a.0, e)),
            None => a, // the only nonzero element is 1
        })
    }
}

/// Montgomery arithmetic modulo an odd `m < 2^63`: `x` is stored as
/// `x R mod m` with `R = 2^64`. A product `(a R)(b R)` is divided by `R`
/// with two multiplications and a shift (REDC), instead of a division by `m`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Montgomery {
    m: u64,
    /// `-1/m mod 2^64`.
    m_neg_inv: u64,
    /// `R^2 mod m`: multiplying by it enters Montgomery form.
    r2: u64,
}

impl Montgomery {
    fn new(m: u64) -> Montgomery {
        debug_assert!(m % 2 == 1 && m < 1 << 63);
        // Newton's iteration doubles the number of correct low bits of 1/m:
        // m * m = 1 (mod 8) for odd m gives 3, so 5 steps give 96 >= 64.
        let mut inv = m;
        for _ in 0..5 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(m.wrapping_mul(inv)));
        }
        let r = (1u128 << 64) % u128::from(m);
        Montgomery {
            m,
            m_neg_inv: inv.wrapping_neg(),
            r2: ((r * r) % u128::from(m)) as u64,
        }
    }

    /// `t / R mod m`, in `0..m`, for `t < m R`.
    #[inline]
    fn redc(&self, t: u128) -> u64 {
        // q = -t/m mod R makes t + q m divisible by R. The sum stays below
        // m R + R m < 2^128 for m < 2^63, and the quotient below 2m.
        let q = (t as u64).wrapping_mul(self.m_neg_inv);
        let u = ((t + u128::from(q) * u128::from(self.m)) >> 64) as u64;
        if u >= self.m { u - self.m } else { u }
    }

    /// `(a R)(b R) / R = a b R`, for `a, b < m`.
    #[inline]
    fn mul(&self, a: u64, b: u64) -> u64 {
        self.redc(u128::from(a) * u128::from(b))
    }

    /// `n R mod m`, for any `n`: `n R^2 < m R` needs no reduction first.
    #[inline]
    fn enter(&self, n: u64) -> u64 {
        self.redc(u128::from(n) * u128::from(self.r2))
    }

    /// `a / R mod m`: the value of a stored `a`.
    #[inline]
    fn leave(&self, a: u64) -> u64 {
        self.redc(u128::from(a))
    }

    /// `a^e`, both in Montgomery form, by repeated squaring.
    fn pow(&self, mut a: u64, mut e: u64) -> u64 {
        let mut r = self.enter(1);
        while e > 0 {
            if e & 1 == 1 {
                r = self.mul(r, a);
            }
            a = self.mul(a, a);
            e >>= 1;
        }
        r
    }
}

/// `a * b mod m`, for `a, b < m`.
fn mul_mod(a: u64, b: u64, m: u64) -> u64 {
    ((u128::from(a) * u128::from(b)) % u128::from(m)) as u64
}

/// `a^e mod m`, for `a < m` and `m > 1`.
fn pow_mod(mut a: u64, mut e: u64, m: u64) -> u64 {
    let mut r = 1;
    while e > 0 {
        if e & 1 == 1 {
            r = mul_mod(r, a, m);
        }
        a = mul_mod(a, a, m);
        e >>= 1;
    }
    r
}

/// Whether `n` is a prime: a Miller–Rabin test with the first twelve primes
/// as bases, which is exact for every `n < 3.3 * 10^24`, so for every `u64`.
pub(crate) fn is_prime(n: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if n < 2 {
        return false;
    }
    for q in BASES {
        if n.is_multiple_of(q) {
            return n == q;
        }
    }
    // Here n is odd and above 37, so every base is below n.
    if n < 1 << 63 {
        // In Montgomery form, which is a bijection: 1 and n - 1 are compared
        // in that form too.
        let m = Montgomery::new(n);
        let (one, minus_one) = (m.enter(1), m.enter(n - 1));
        miller_rabin(
            n,
            BASES,
            one,
            minus_one,
            |a, e| m.pow(m.enter(a), e),
            |x| m.mul(x, x),
        )
    } else {
        miller_rabin(
            n,
            BASES,
            1,
            n - 1,
            |a, e| pow_mod(a, e, n),
            |x| mul_mod(x, x, n),
        )
    }
}

/// The Miller–Rabin test of an odd `n > 37` with the given bases, where
/// `pow(a, e)` is `a^e` and `square(x)` is `x^2`, both modulo `n` in some
/// representation in which 1 and `n - 1` are `one` and `minus_one`.
fn miller_rabin(
    n: u64,
    bases: [u64; 12],
    one: u64,
    minus_one: u64,
    pow: impl Fn(u64, u64) -> u64,
    square: impl Fn(u64) -> u64,
) -> bool {
    let s = (n - 1).trailing_zeros();
    let d = (n - 1) >> s;
    'bases: for a in bases {
        let mut x = pow(a, d);
        if x == one || x == minus_one {
            continue;
        }
        for _ in 1..s {
            x = square(x);
            if x == minus_one {
                continue 'bases;
            }
        }
        return false;
    }
    true
}
