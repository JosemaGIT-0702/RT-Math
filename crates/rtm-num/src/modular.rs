// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tools of modular algorithms: Chinese remainders and rational
//! reconstruction.
//!
//! A modular algorithm computes a rational result from its images modulo
//! several primes, where every number fits in a machine word (see
//! [`PrimeField`](crate::PrimeField)). The images are combined into one
//! residue modulo the product of the primes
//! ([`Integer::chinese_remainder`]), and the rational is read back from that
//! residue ([`Rational::reconstruct`]) once the product is large enough. One
//! more prime confirms it.

use dashu_int::ops::{ExtendedGcd, Gcd};
use dashu_int::{IBig, UBig};

use crate::error::ModulusError;
use crate::integer::Integer;
use crate::rational::Rational;

#[cfg(test)]
mod tests;

impl Integer {
    /// The smallest `x >= 0` with `x = r (mod m)` for every pair
    /// `(r, m)` of a residue and a modulus, like
    /// `ChineseRemainder[residues, moduli]`. It is unique modulo the least
    /// common multiple of the moduli.
    ///
    /// The moduli need not be coprime: `x = 1 (mod 4)` and `x = 3 (mod 6)`
    /// give 9.
    ///
    /// ```
    /// use rtm_num::Integer;
    ///
    /// let (r, m) = ([Integer::from(1), Integer::from(3)], [Integer::from(4), Integer::from(6)]);
    /// let x = Integer::chinese_remainder(r.iter().zip(&m)).unwrap();
    /// assert_eq!(x, Some(Integer::from(9)));
    /// ```
    ///
    /// Taking pairs, rather than Mathematica's two lists, means the lists
    /// cannot differ in length here; checking that is the caller's job.
    ///
    /// Combining a residue modulo a huge `m` with one modulo a word-sized
    /// prime costs time linear in the size of `m`, so building a residue one
    /// prime at a time costs quadratic time in total.
    ///
    /// Returns `Ok(None)` when no `x` exists, as for `x = 1 (mod 4)` and
    /// `x = 2 (mod 6)`, where Mathematica leaves the expression unevaluated.
    ///
    /// # Errors
    ///
    /// [`ModulusError::NotPositive`] if a modulus is 0 or negative, and
    /// [`ModulusError::NoModuli`] if there are no pairs. These come first:
    /// a system with a bad modulus is an error even if it has no solution.
    pub fn chinese_remainder<'a>(
        system: impl IntoIterator<Item = (&'a Integer, &'a Integer)>,
    ) -> Result<Option<Integer>, ModulusError> {
        // The solution so far: x modulo m, with 0 <= x < m. None once two
        // residues disagree; the moduli are still checked after that.
        let mut solution = Some((IBig::ZERO, IBig::ONE));
        let mut empty = true;
        for (r, n) in system {
            empty = false;
            if !n.is_positive() {
                return Err(ModulusError::NotPositive);
            }
            if let Some((x, m)) = &solution {
                solution = combine(x, m, &r.ibig(), &n.ibig());
            }
        }
        if empty {
            return Err(ModulusError::NoModuli);
        }
        Ok(solution.map(|(x, _)| Integer::from_ibig(x)))
    }
}

/// The `y` with `y = x (mod m)` and `y = r (mod n)`, `0 <= y < lcm(m, n)`,
/// and that lcm, for `0 <= x < m` and `n > 0`.
fn combine(x: &IBig, m: &IBig, r: &IBig, n: &IBig) -> Option<(IBig, IBig)> {
    // y = x + m t, with m t = r - x (mod n). Reducing m first keeps every
    // step but the last cheap when n is small and m huge.
    let u = floor_mod(m, n);
    let (g, s, _) = (&u).gcd_ext(n); // g = s u (mod n)
    let g = IBig::from(g);
    let d = floor_mod(&(r - x), n);
    if !(&d % &g).is_zero() {
        return None; // x and r differ modulo gcd(m, n)
    }
    let n_g = n / &g;
    let t = floor_mod(&((d / &g) * s), &n_g);
    // 0 <= x + m t <= (m - 1) + m (n/g - 1) < m n/g = lcm(m, n).
    Some((x + m * t, m * n_g))
}

/// `a mod b` in `0..b`, for `b > 0`.
fn floor_mod(a: &IBig, b: &IBig) -> IBig {
    let r = a % b; // has the sign of a
    if r < IBig::ZERO { r + b } else { r }
}

impl Rational {
    /// The fraction `a/b` with `a = b x (mod m)`, `|a|` and `b` at most
    /// `sqrt((m - 1)/2)`, and `b` coprime to `m`: the rational whose residue
    /// modulo `m` is `x` (Wang's rational reconstruction).
    ///
    /// When such a fraction exists, it is unique. Every rational `a/b` with
    /// `2 max(|a|, b)^2 < m` and `b` coprime to `m` is recovered from its
    /// residue, so a large enough `m` always gives the right answer; see the
    /// example for how to tell when `m` is large enough.
    ///
    /// Returns `Ok(None)` if no such fraction exists. Mathematica has no
    /// equivalent built-in function.
    ///
    /// The cost is that of the plain extended Euclidean algorithm, quadratic
    /// in the size of `m` with one big-number quotient per step: about 0.3 ms
    /// for a 2000-bit modulus and 0.9 s for a 200 000-bit one.
    ///
    /// # Errors
    ///
    /// [`ModulusError::NotPositive`] if `m` is 0 or negative, and
    /// [`ModulusError::TooSmall`] if `m` is 1 or 2: there the bound is 0,
    /// which leaves no room for any denominator.
    ///
    /// # Example
    ///
    /// A modular algorithm computes a rational from its images modulo
    /// primes, combines them, and stops when one more prime confirms the
    /// reconstructed answer:
    ///
    /// ```
    /// use rtm_num::{Integer, PrimeField, Rational};
    ///
    /// let r: Rational = Rational::new(Integer::from(-123_456_789_123_456_789_i64),
    ///                                 Integer::from(987_654_321_987_654_321_i64)).unwrap();
    /// let (mut x, mut m) = (Integer::ZERO, Integer::ONE);
    /// let mut found = None;
    /// for f in PrimeField::largest() {
    ///     // The image of the result modulo this prime (here simply r mod p).
    ///     let image = f.to_integer(f.reduce_rational(&r).unwrap());
    ///     let p = Integer::from(f.modulus());
    ///     x = Integer::chinese_remainder([(&x, &m), (&image, &p)]).unwrap().unwrap();
    ///     m = &m * &p;
    ///     let guess = Rational::reconstruct(&x, &m).unwrap();
    ///     if guess.is_some() && guess == found {
    ///         break; // the same answer from one more prime
    ///     }
    ///     found = guess;
    /// }
    /// assert_eq!(found, Some(r));
    /// ```
    pub fn reconstruct(x: &Integer, m: &Integer) -> Result<Option<Rational>, ModulusError> {
        if !m.is_positive() {
            return Err(ModulusError::NotPositive);
        }
        if *m < Integer::from(3) {
            return Err(ModulusError::TooSmall);
        }
        let m = m.ibig();
        // The bound N = floor(sqrt((m - 1)/2)), so that 2 N^2 < m.
        let half = UBig::try_from(&*m - IBig::ONE).expect("m >= 1") >> 1;
        let bound = IBig::from(half.nth_root(2));
        // Extended Euclid on (m, x), keeping r_i = t_i x (mod m), stopped at
        // the first remainder within the bound (Wang's algorithm).
        let (mut r0, mut r1) = ((*m).clone(), floor_mod(&x.ibig(), &m));
        let (mut t0, mut t1) = (IBig::ZERO, IBig::ONE);
        while r1 > bound {
            let q = &r0 / &r1;
            let r2 = &r0 - &q * &r1;
            let t2 = &t0 - &q * &t1;
            (r0, r1, t0, t1) = (r1, r2, t1, t2);
        }
        // r1 = t1 x (mod m). A common factor of t1 and m divides r1 too, so
        // gcd(r1, t1) = 1 also ensures that t1 is coprime to m.
        if t1 > bound || t1 < -&bound || (&r1).gcd(&t1) != UBig::ONE {
            return Ok(None);
        }
        let (a, b) = if t1 < IBig::ZERO {
            (-r1, -t1)
        } else {
            (r1, t1)
        };
        let r = Rational::new(Integer::from_ibig(a), Integer::from_ibig(b)).expect("b > 0");
        Ok(Some(r))
    }
}
