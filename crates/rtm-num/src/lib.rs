// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exact and arbitrary-precision numbers: integers, rationals, finite fields, reals
//! and complex numbers.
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
//! | [`Number`] | any of the three, or a complex number whose parts are any of them; a whole fraction is always an `Integer` | any number, including `Complex` |
//! | [`PrimeField`], [`Zp`] | integers modulo a prime below `2^63` | `FiniteField` |
//!
//! Arithmetic that mixes types goes through [`Number`], which also holds
//! the complex numbers (see [Complex numbers](#complex-numbers)): an exact number and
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
//! # Complex numbers
//!
//! A complex number is a [`Number`], not a type of its own, so it is an
//! atom as `Complex[1, 2]` is in Mathematica. Build one with
//! [`Number::complex`] or [`Number::i`]; read it with [`Number::re`],
//! [`Number::im`] and [`Number::is_complex`]. The rules are Mathematica's
//! (RFC 0001, "Complex numbers"):
//!
//! - **Normal form.** An exact 0 imaginary part gives a real number: `(1 +
//!   2 I) (1 - 2 I)` is the integer 5. An inexact 0 stays: `1. + 0. I` is
//!   complex. A machine part makes both parts machine reals; otherwise each
//!   part keeps its own type, so `1 + 2.`30 I` keeps the exact 1.
//! - **Storage.** `Number` stays 32 bytes. Machine complex numbers hold
//!   their two `f64` parts inline and never allocate; the others keep their
//!   parts behind one pointer.
//! - **Arithmetic** follows the rules of the real types part by part. Big
//!   parts are correctly rounded, each part on its own, like every other
//!   big-real result. Machine parts use the standard formulas (fused
//!   multiply-add, a division that cannot overflow, repeated squaring),
//!   built only from IEEE operations, so every platform gives the same
//!   digits.
//! - **Powers and roots.** Every integer power has a value. A square root
//!   `z^(p/2)` of a negative or complex number has one when it is exact,
//!   that is a Gaussian rational (`(3 + 4 I)^(1/2)` is `2 + I`), or when
//!   `z` is inexact; so has a root of any degree of an exact complex
//!   number whose principal root is a Gaussian rational
//!   (`(2 + 11 I)^(1/3)` is `2 + I`). Other roots and non-integer
//!   exponents give `Ok(None)` (see [Not yet](#not-yet)): the evaluator
//!   writes exact ones in Mathematica's form, with
//!   [`Integer::partial_factors`], the primes below 2^16 and a perfect
//!   power, as Mathematica takes numbers apart for roots (beyond `i64`,
//!   with one remainder by the product of a run of primes that fits in a
//!   machine word).
//! - **`abs`** is exact when the result is rational (`|3 + 4 I|` is 5) and
//!   `Ok(None)` otherwise (`|1 + I|` is `Sqrt[2]`); with inexact parts it is
//!   a real. `floor`, `ceil` and `round` work part by part.
//!
//! ```
//! use rtm_num::{Integer, Number, Rational};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let n = |k: i64| Number::from(Integer::from(k));
//! let z = Number::complex(n(1), n(2))?;
//! assert_eq!(z.to_string(), "1 + 2*I");
//! assert_eq!(z.checked_mul(&z.conjugate())?, n(5));
//! assert_eq!(z.pow(&n(2))?.unwrap().to_string(), "-3 + 4*I");
//!
//! let half = Number::from(Rational::new(Integer::from(1), Integer::from(2))?);
//! assert_eq!(n(-4).pow(&half)?.unwrap().to_string(), "2*I");
//!
//! // A machine part makes both parts machine reals.
//! let w = Number::complex("1.5".parse()?, n(2))?;
//! assert_eq!(w.to_string(), "1.5 + 2.*I");
//! # Ok(())
//! # }
//! ```
//!
//! # Elementary functions
//!
//! [`Number::exp`], [`Number::ln`], [`Number::sin`], [`Number::cos`] and
//! [`Number::tan`] give values for machine numbers, real or complex;
//! [`Number::pow`] gives them for inexact exponents when a machine number
//! is involved (`2^0.5`, `2.^I`, `(-2)^0.5`), and for roots of any degree
//! of negative or complex machine numbers (`(-8.)^(1/3)`). Exact numbers
//! give `Ok(None)`: their exact values are the evaluator's. So do big
//! reals, until Phase 3.
//!
//! Real values come from the `libm` crate, a Rust port of musl's, so every
//! platform gives the same digits; complex ones from the standard formulas
//! on them (`e^(a + b I) = e^a (cos b + I sin b)`, `z^w = e^(w log z)`,
//! and Mathematica's `|x|^y (cos πy + I sin πy)` for a negative `x`). A
//! result beyond the range of `f64` is a big real with 53 bits, as for
//! arithmetic: `e^1000.` is about ``1.97`15.9*^434``. The logarithm of 0
//! is [`NumError::Indeterminate`], as `Log[0.]` in Mathematica, and a
//! negative number has a complex logarithm.
//!
//! ```
//! use rtm_num::Number;
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let x: Number = "2.".parse()?;
//! assert_eq!(x.ln()?.unwrap().to_string(), "0.6931471805599453");
//! let minus: Number = "-1.".parse()?;
//! assert_eq!(minus.ln()?.unwrap().to_string(), "0. + 3.141592653589793*I");
//! let half: Number = "0.5".parse()?;
//! assert_eq!("2".parse::<Number>()?.pow(&half)?.unwrap().to_string(), "1.4142135623730951");
//! # Ok(())
//! # }
//! ```
//!
//! # Order, equality and hashing
//!
//! [`Ord`] is RFC 0001's user order: by value, and for equal values exact
//! numbers first, then machine reals, then big reals by precision. Complex
//! numbers compare by real part, then by imaginary part, a real number
//! having an exact 0 imaginary part: `-I < 0 < I`. `==` and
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
//! - **Complex numbers sort by real part, then imaginary part** (`-I < 0 <
//!   I`), where Mathematica's `Sort` compares the size of the imaginary part
//!   first (`0, -I, I`).
//! - **Elementary functions of machine numbers may differ in the last
//!   digit.** `libm` is within an ulp but not always correctly rounded:
//!   `e^1.` is `2.7182818284590455` here, `2.718281828459045` (correctly
//!   rounded) in Mathematica. Its `pow` is off by an ulp in about one case
//!   in ten: `2.^1.5` is `2.82842712474619`, `2.8284271247461903` in
//!   Mathematica. Correctly rounded functions come with Phase 3.
//! - The tangent of the `f64` nearest `π/2` with an imaginary `0.` is a
//!   number here, `ComplexInfinity` in Mathematica (the real tangent is a
//!   number in both).
//! - **Machine complex results may differ in the last digit.** Ours come
//!   from fixed IEEE formulas and are the same on every platform;
//!   Mathematica's are not correctly rounded either. `(1. + 2. I)/(3. + 4.
//!   I)` is `0.44 + 0.08 I` here, `0.44 + 0.07999999999999999 I` there.
//! - For a complex `z` with big parts, **`z^0` keeps the precision of
//!   `z`**, as for big reals: ``(1.5`30 + 2.5`30 I)^0`` is ``1.`30 + 0.`30
//!   I``, where Mathematica gives the exact 1. With machine parts both give
//!   `1. + 0. I`.
//! - **Prime fields** use primes below `2^63`; Mathematica accepts any.
//! - **Chinese remainders** take (residue, modulus) pairs, and a modulus
//!   that is not positive or an empty system is an error, where
//!   Mathematica leaves `ChineseRemainder` unevaluated. The optional lower
//!   bound (`ChineseRemainder[r, m, d]`) is left to the evaluator.
//!
//! # Not yet
//!
//! - Elementary functions of big reals, and powers with an inexact exponent
//!   and no machine number (``2^1.5`30``): Phase 3, with correctly rounded
//!   machine values. Until then they give `Ok(None)`.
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
//! Complex numbers (`cargo bench -p rtm-num --bench complex`, Apple
//! Silicon): a machine complex sum, product or quotient takes about 5 ns
//! without allocating, against 3 ns for machine reals. Exact Gaussian
//! arithmetic costs 2 to 2.5 times the same work done by hand with
//! [`Rational`]s. With big parts, correct rounding costs up to 3 times the
//! textbook formulas on the backend at a few dozen digits and about the
//! same at thousands; products beyond about 150 digits use three big
//! multiplications instead of four and are faster than the textbook ones
//! (a quarter less time at 3000 digits). At thousands of digits everything
//! is bound by the backend's multiplication.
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
