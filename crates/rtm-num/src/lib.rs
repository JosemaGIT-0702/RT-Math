// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exact and arbitrary-precision numbers: integers, rationals, finite fields, reals.
//!
//! This is the number layer of RT-Math. It knows nothing about expressions:
//! the evaluator builds `Plus`, `Power` and the rest on top of it. The number
//! tower is specified in RFC 0001 ("Number tower").
//!
//! # The types
//!
//! | Type | Holds | Mathematica |
//! |---|---|---|
//! | [`Integer`] | integers of any size; `i64` values stay inline, without allocating | `Integer` |
//! | [`Rational`] | fractions in lowest terms, with a positive denominator | `Rational` |
//! | [`Real`] | machine reals (`f64`) and big reals with a [`Precision`] in bits | `Real` |
//! | [`Number`] | any of the three; a whole fraction is always an `Integer` | any number |
//! | [`PrimeField`], [`Zp`] | integers modulo a prime below `2^63` | `FiniteField` |
//!
//! Arithmetic that mixes types goes through [`Number`]: an exact number and
//! a machine real give a machine real; an exact number and a big real give
//! the exact result correctly rounded to the big real's precision. Elements
//! of prime fields are not numbers, as in Mathematica, and never mix with
//! the others.
//!
//! ```
//! use rtm_num::{Integer, Number, NumError, Rational};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let n = |k: i64| Number::from(Integer::from(k));
//! let third = n(1).checked_div(&n(3))?;
//! assert_eq!(third.checked_add(&third)?.to_string(), "2/3");
//!
//! // Literals are read as in Mathematica: 30 digits of precision here.
//! let x: Number = "1.5`30".parse()?;
//! assert_eq!(x.checked_mul(&third)?.to_string(), "0.5`30.");
//!
//! // Powers without a number result stay symbolic: Ok(None).
//! let half = Number::from(Rational::new(Integer::from(1), Integer::from(2))?);
//! assert_eq!(n(4).pow(&half)?, Some(n(2)));
//! assert_eq!(n(2).pow(&half)?, None);
//!
//! // Undefined results are errors.
//! assert_eq!(n(1).checked_div(&n(0)), Err(NumError::DivisionByZero));
//! assert_eq!(n(0).pow(&n(0)), Err(NumError::Indeterminate));
//! # Ok(())
//! # }
//! ```
//!
//! # Errors and missing results
//!
//! Operations that can fail return a `Result`; an undefined result is never
//! a panic:
//!
//! - [`NumError`]: a result with no value (`1/0`, `0/0`, `0^0`) or one that
//!   cannot exist at all (`2^(2^70)`, beyond memory; big reals beyond
//!   `2^(±2^63)`). The evaluator turns these into a `Failure`.
//! - [`ParseNumberError`]: text that is not a number literal.
//! - [`ModulusError`]: a modulus that cannot be used, such as a prime field
//!   modulo 6.
//!
//! `Ok(None)` means that the operation is fine but has no number result
//! here, so the expression should stay as it is: `2^(1/2)`, a Chinese
//! remainder system with no solution, a residue that is no small fraction.
//!
//! There are no limits on the size of results: `3^(10^9)` is computed if
//! memory allows. Limits are a policy of the evaluator.
//!
//! # Reals
//!
//! Machine reals are `f64`s, never infinite, NaN or `-0.`. A machine result
//! outside the normal `f64` range becomes a big real with 53 bits, so no
//! value is ever lost silently.
//!
//! Big reals have a precision in bits; `n` decimal digits mean
//! `ceil(n log2 10)` bits. Every operation, including reading and writing
//! text, is **correctly rounded**: the result is the exact value rounded to
//! the nearest representable one (ties to even). Printing gives the
//! shortest digits that read back as the same value.
//!
//! In Phase 1 big reals have a fixed precision and an error radius of 0.
//! Ball arithmetic (Phase 3, RFC 0001) will track rigorous error bounds
//! without changing this API, but results will change then.
//!
//! # Order, equality and hashing
//!
//! [`Ord`] is RFC 0001's user order: by value, and for equal values exact
//! numbers first, then machine reals, then big reals by precision. `==` and
//! hashing compare representations, so `1`, `1.` and ``1.`30`` are three
//! different values. Hashes are for in-memory tables only and are not
//! stable across versions.
//!
//! # Modular algorithms
//!
//! A large exact computation can run modulo machine-sized primes, where
//! every number fits in one word. [`PrimeField::largest`] gives the primes,
//! [`Integer::chinese_remainder`] combines the results modulo each prime,
//! and [`Rational::reconstruct`] reads the rational result back; its
//! documentation shows the whole loop.
//!
//! # Differences from Mathematica
//!
//! Where results differ from Mathematica's, the difference is deliberate:
//!
//! - **Undefined results are errors**, which the evaluator reports as a
//!   `Failure` (RFC 0002, deviation 4), where Mathematica returns
//!   `ComplexInfinity` or `Indeterminate`. `0^-1` in a prime field is
//!   [`NumError::DivisionByZero`], as everywhere else; Mathematica gives
//!   `Indeterminate` there.
//! - **Big reals keep their precision.** Results are correctly rounded at
//!   the lower precision of the operands, where Mathematica's significance
//!   arithmetic lowers it: ``N[2, 30]^3`` has 30 digits here, 29.5 there.
//! - **Machine underflow gives a big real** with 53 bits, where Mathematica
//!   returns `0.`. Literals just below the smallest normal `f64`, such as
//!   `2.2250738585072010*^-308`, are big reals too; Mathematica rounds them
//!   up to `$MinMachineNumber`.
//! - For a big real `x`, **`x^0` is 1 at the precision of `x`**, and an
//!   **exact 0 times `x` is a big zero**; Mathematica gives the exact 1 and
//!   the exact 0.
//! - ``0.`30`` is a big zero, where Mathematica gives a machine `0.`; a long
//!   literal of zeros such as `0.000000000000000000000` is a machine `0.`,
//!   where Mathematica gives a zero with an accuracy (```0``21.```).
//! - **Big reals print the shortest digits** that read back as the same
//!   value at the same precision, positional for decimal exponents from -5
//!   to 5: ``0.00001`30.``, where Mathematica prints ``1.`30.*^-5``.
//! - **Accuracy marks** (```1.5``30```) are rejected until Phase 3.
//! - **Prime fields** use primes below `2^63`; Mathematica accepts any.
//! - **Chinese remainders** take (residue, modulus) pairs, and a modulus
//!   that is not positive or an empty system is an error, where
//!   Mathematica leaves `ChineseRemainder` unevaluated. The optional lower
//!   bound (`ChineseRemainder[r, m, d]`) is left to the evaluator.
//!
//! # Not yet
//!
//! - Real exponents (`2^0.5`) and other elementary functions: Phase 3. Until
//!   then [`Number::pow`] gives `Ok(None)` for them.
//! - Ball arithmetic and accuracy marks: Phase 3.
//! - Faster algorithms for very large numbers. GCDs use the backend's
//!   Lehmer algorithm, quadratic; a half-GCD would be subquadratic.
//!   [`Rational::reconstruct`] runs the plain extended Euclidean algorithm,
//!   one big quotient per step: a Lehmer-style version would be much faster
//!   (an estimated 40 times on a 200 000-bit modulus), and a half-GCD
//!   subquadratic. Chinese remainders added one prime at a time already take
//!   linear time per prime; many residues combined at once could use a
//!   product tree.
//!
//! # Performance
//!
//! `cargo bench -p rtm-num` times every type next to the machine types and
//! the raw backend. In short: small integers and fractions never allocate
//! and are 2 to 3.5 times faster than the backend's; big integers cost what
//! the backend costs; prime-field products use Montgomery form.
//!
//! The big-number backend (`dashu`) is an implementation detail: no backend
//! type appears in this API, so it can change without breaking dependents.

#![warn(missing_docs)]

mod error;
mod gaussian;
mod integer;
mod modular;
mod number;
mod rational;
mod real;
#[cfg(test)]
mod test_util;
mod zp;

pub use error::{ModulusError, NumError, ParseNumberError};
pub use integer::Integer;
pub use number::Number;
pub use rational::Rational;
pub use real::{Precision, Real};
pub use zp::{PrimeField, Zp};
