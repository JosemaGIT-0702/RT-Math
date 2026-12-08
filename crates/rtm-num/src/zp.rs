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
//! to is not detected and gives meaningless values.
//!
//! Elements are not numbers in the sense of [`Number`](crate::Number): they
//! never mix with integers, rationals or reals in arithmetic, as Mathematica's
//! `FiniteFieldElement` is not `NumberQ`. Exact numbers enter a field through
//! [`PrimeField::reduce`] and [`PrimeField::reduce_rational`].

use core::fmt;

use crate::error::NumError;
use crate::{Integer, Rational};

#[cfg(test)]
mod tests;

/// The field of integers modulo a prime `p`, for primes below `2^63`.
///
/// The bound keeps every element and every sum of two elements inside a
/// machine word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrimeField {
    /// The prime, below `2^63`.
    p: u64,
}

/// An element of a [`PrimeField`].
///
/// Its stored form is private: read its value with [`PrimeField::to_u64`].
/// Equality and hashing compare stored forms, which is meaningful only
/// between elements of the same field. There is no order: fields have none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Zp(u64);

/// The modulus given to [`PrimeField::new`] cannot define a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModulusError {
    /// The modulus is not a prime, as in `FiniteField[6]`.
    NotPrime,
    /// The modulus is not below `2^63`. Mathematica accepts primes of any
    /// size; here elements must fit in a machine word.
    TooLarge,
}

impl fmt::Display for ModulusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ModulusError::NotPrime => "modulus is not a prime",
            ModulusError::TooLarge => "modulus is not below 2^63",
        })
    }
}

impl std::error::Error for ModulusError {}

impl Zp {
    /// Whether this is the field's 0, the same in every field.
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
            Ok(PrimeField { p })
        }
    }

    /// The prime `p`.
    pub fn modulus(&self) -> u64 {
        self.p
    }

    /// The element 0.
    pub fn zero(&self) -> Zp {
        Zp(0)
    }

    /// The element 1.
    pub fn one(&self) -> Zp {
        Zp(1)
    }

    /// Whether `a` is the element 1.
    pub fn is_one(&self, a: Zp) -> bool {
        a.0 == 1
    }

    /// `n mod p`.
    pub fn reduce_u64(&self, n: u64) -> Zp {
        Zp(n % self.p)
    }

    /// `n mod p`; negative `n` give `p - (|n| mod p)`, like `Mod[n, p]`.
    pub fn reduce_i64(&self, n: i64) -> Zp {
        // p < 2^63 fits in an i64, and rem_euclid is never negative.
        Zp(n.rem_euclid(self.p as i64) as u64)
    }

    /// `n mod p`, like `Mod[n, p]`.
    pub fn reduce(&self, n: &Integer) -> Zp {
        match n.to_i64() {
            Some(n) => self.reduce_i64(n),
            None => {
                let r = n.rem_floor(&Integer::from(self.p)).expect("p is not 0");
                Zp(r.to_u64().expect("0 <= r < p"))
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
    pub fn to_u64(&self, a: Zp) -> u64 {
        a.0
    }

    /// The value of `a`, in `0..p`, as an [`Integer`].
    pub fn to_integer(&self, a: Zp) -> Integer {
        Integer::from(a.0)
    }

    /// `a + b`.
    pub fn add(&self, a: Zp, b: Zp) -> Zp {
        // Both are below 2^63, so the sum fits in a u64.
        let s = a.0 + b.0;
        Zp(if s >= self.p { s - self.p } else { s })
    }

    /// `a - b`.
    pub fn sub(&self, a: Zp, b: Zp) -> Zp {
        Zp(if a.0 >= b.0 {
            a.0 - b.0
        } else {
            a.0 + self.p - b.0
        })
    }

    /// `-a`.
    pub fn neg(&self, a: Zp) -> Zp {
        Zp(if a.0 == 0 { 0 } else { self.p - a.0 })
    }

    /// `a * b`.
    pub fn mul(&self, a: Zp, b: Zp) -> Zp {
        Zp(mul_mod(a.0, b.0, self.p))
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
        let (mut r0, mut r1) = (self.p, a.0);
        let (mut t0, mut t1) = (0i128, 1i128);
        while r1 != 0 {
            let q = r0 / r1;
            (r0, r1) = (r1, r0 - q * r1);
            (t0, t1) = (t1, t0 - i128::from(q) * t1);
        }
        debug_assert_eq!(r0, 1, "p is prime");
        Ok(Zp(t0.rem_euclid(i128::from(self.p)) as u64))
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
        Ok(Zp(pow_mod(
            a.0,
            e.to_u64().expect("0 <= e < p - 1"),
            self.p,
        )))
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
        if n % q == 0 {
            return n == q;
        }
    }
    // Here n is odd and above 37, so every base is below n.
    let s = (n - 1).trailing_zeros();
    let d = (n - 1) >> s;
    'bases: for a in BASES {
        let mut x = pow_mod(a, d, n);
        if x == 1 || x == n - 1 {
            continue;
        }
        for _ in 1..s {
            x = mul_mod(x, x, n);
            if x == n - 1 {
                continue 'bases;
            }
        }
        return false;
    }
    true
}
