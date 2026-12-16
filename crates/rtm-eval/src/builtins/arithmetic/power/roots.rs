// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exact powers of numbers that are not numbers, in Mathematica's form
//! (checked against Mathematica 15).
//!
//! A real or imaginary base `b` is taken apart into factors: the primes
//! below 2^16 and a perfect power for what remains of its numerator and
//! denominator ([`Integer::partial_factors`]), and its unit `-1`
//! (`(-1)^1`) or `±I` (`(-1)^(±1/2)`). Each factor `m^k` gets the exponent
//! `k r` of `b^r`, split into an integer part, rounded toward 0, which goes
//! into the number in front, and the rest. The unit's exponent is taken
//! into `[0, 1)` instead, `(-1)^(1/2)` being `I`. Factors with the same
//! rest in absolute value are multiplied into one base, each to the sign
//! of its rest:
//!
//! - `12^(1/2)` is `2 Sqrt[3]`, `12^(1/3)` is `2^(2/3) 3^(1/3)`,
//!   `(2/3)^(1/2)` stays `Sqrt[2/3]`, `(3/8)^(1/2)` is `Sqrt[3/2]/2`;
//! - a base with numerator 1 is written with a negative exponent:
//!   `(1/4)^(1/3)` is `2^(-2/3)`;
//! - `(-8)^(1/3)` is `2 (-1)^(1/3)`, `(-12)^(1/3)` is `(-3)^(1/3) 2^(2/3)`,
//!   `(-2)^(-1/3)` is `-(-1)^(2/3) 2^(-1/3)`, `(-2)^(1/2)` is `I Sqrt[2]`,
//!   `(3 I)^(1/2)` is `(-1)^(1/4) Sqrt[3]`.
//!
//! A complex base `z` whose root is not a Gaussian rational is its content
//! `c`, a positive rational, times a Gaussian integer `w` whose parts have
//! no common factor. If the root of `w` is a Gaussian integer `v`, `z^r` is
//! `c^r v^p` (`(9 + 12 I)^(1/2)` is `(2 + I) Sqrt[3]`); otherwise the
//! perfect `q`-th power `C^q` in `c` comes out, `C^p (z/C^q)^r`
//! (`(12 + 12 I)^(1/2)` is `2 Sqrt[3 + 3 I]`).

use rtm_core::{Expr, system};
use rtm_num::{Integer, Number, Rational};

use crate::builtins::Outcome;

use super::changed;

/// `base^r`, the call `e`, for an exact `base` and a fraction `r` whose
/// power is not a number.
pub(super) fn root(e: &Expr, base: &Number, r: &Rational) -> Outcome {
    if base.is_complex() && !base.re().is_zero() {
        return gaussian(e, base, r);
    }
    // base = (-1)^unit size.
    let (unit, size) = if base.is_complex() {
        let im = rational(&base.im());
        let half = Rational::new(Integer::from(im.signum()), Integer::from(2)).expect("2 > 0");
        (Some(half), im.abs())
    } else {
        let x = rational(base);
        (
            (x.is_negative()).then(|| Rational::from(Integer::ONE)),
            x.abs(),
        )
    };
    let mut coefficient = Number::ONE;
    // The bases by the absolute value of their exponents.
    let mut groups: Vec<(Rational, Rational)> = Vec::new();
    let mut group = |exponent: Rational, factor: Rational| match groups
        .iter_mut()
        .find(|(f, _)| *f == exponent)
    {
        Some((_, b)) => *b = &*b * &factor,
        None => groups.push((exponent, factor)),
    };
    let atoms = size
        .numer()
        .partial_factors()
        .into_iter()
        .map(|(m, k)| (m, Integer::from(k)))
        .chain(
            size.denom()
                .partial_factors()
                .into_iter()
                .map(|(m, k)| (m, -Integer::from(k))),
        );
    for (m, k) in atoms {
        let x = &Rational::from(k) * r;
        let whole = if x.is_negative() { x.ceil() } else { x.floor() };
        let rest = &x - &Rational::from(whole.clone());
        if !whole.is_zero() {
            let factor = Number::from(m.clone())
                .pow(&Number::from(whole))
                .expect("a power of an integer factor")
                .expect("exact");
            coefficient = coefficient.checked_mul(&factor).expect("exact");
        }
        if !rest.is_zero() {
            let factor = Rational::from(m);
            if rest.is_negative() {
                group(-rest, factor.recip().expect("m > 1"));
            } else {
                group(rest, factor);
            }
        }
    }
    if let Some(u) = unit {
        // (-1)^x with x in [0, 1), and the sign of the whole turns.
        let x = &u * r;
        let whole = x.floor();
        let rest = &x - &Rational::from(whole.clone());
        if whole.is_odd() {
            coefficient = -coefficient;
        }
        if rest == Rational::new(Integer::ONE, Integer::from(2)).expect("2 > 0") {
            coefficient = coefficient.checked_mul(&Number::i()).expect("exact");
        } else if !rest.is_zero() {
            group(rest, Rational::from(Integer::MINUS_ONE));
        }
    }
    let mut factors: Vec<Expr> = Vec::with_capacity(groups.len() + 1);
    if !(coefficient.is_one()) {
        factors.push(Expr::number(coefficient));
    }
    for (exponent, b) in groups {
        factors.push(if b.numer().is_one() {
            power(Rational::from(b.denom().clone()), -exponent)
        } else {
            power(b, exponent)
        });
    }
    let value = match factors.len() {
        0 => Expr::number(1),
        1 => factors.pop().expect("one factor"),
        _ => Expr::normal(system::Times, factors),
    };
    changed(value, e)
}

/// `z^r` for a complex `z` with nonzero parts whose root is not a
/// Gaussian rational.
fn gaussian(e: &Expr, z: &Number, r: &Rational) -> Outcome {
    let (re, im) = (rational(&z.re()), rational(&z.im()));
    // z = c w: the content c = g / d, w = (a + b I) / g.
    let d = re.denom().lcm(im.denom());
    let a = re.numer() * &d.div_floor(re.denom()).expect("d > 0");
    let b = im.numer() * &d.div_floor(im.denom()).expect("d > 0");
    let g = a.gcd(&b);
    let content = Rational::new(g.clone(), d).expect("d > 0");
    let unit_part = |x: &Integer| Number::from(x.div_floor(&g).expect("g > 0"));
    let w = Number::complex(unit_part(&a), unit_part(&b)).expect("exact parts");
    let (p, q) = (r.numer(), r.denom());
    let p_number = Number::from(p.clone());
    let one_over_q = Number::from(Rational::new(Integer::ONE, q.clone()).expect("q > 0"));
    if let Ok(Some(v)) = w.pow(&one_over_q)
        && let Ok(Some(v)) = v.pow(&p_number)
    {
        let value = Expr::normal(system::Times, [Expr::number(v), power(content, r.clone())]);
        return changed(value, e);
    }
    // The perfect q-th power in the content: C^q.
    let Some(k) = q.to_u64() else {
        return Outcome::Unevaluated;
    };
    let perfect = |n: &Integer| -> Integer {
        let mut c = Integer::ONE;
        for (m, j) in n.partial_factors() {
            if j >= k {
                c *= m.pow(j / k).expect("a factor of n");
            }
        }
        c
    };
    let big_c = Rational::new(perfect(content.numer()), perfect(content.denom())).expect("> 0");
    if big_c.is_one() {
        return Outcome::Unevaluated;
    }
    let c_q = big_c.pow(k).expect("a factor of the content");
    let rest = content.checked_div(&c_q).expect("C > 0");
    let rest_w = w.checked_mul(&Number::from(rest)).expect("exact");
    let outside = Number::from(big_c)
        .pow(&p_number)
        .expect("exact")
        .expect("exact");
    let value = Expr::normal(
        system::Times,
        [
            Expr::number(outside),
            Expr::normal(
                system::Power,
                [Expr::number(rest_w), Expr::number(Number::from(r.clone()))],
            ),
        ],
    );
    changed(value, e)
}

/// `b^x` for exact rationals.
fn power(b: Rational, x: Rational) -> Expr {
    Expr::normal(
        system::Power,
        [Expr::number(Number::from(b)), Expr::number(Number::from(x))],
    )
}

/// An exact real number as a rational.
fn rational(x: &Number) -> Rational {
    match (x.as_integer(), x.as_rational()) {
        (Some(i), _) => Rational::from(i.clone()),
        (_, Some(q)) => q.clone(),
        _ => unreachable!("an exact real: {x}"),
    }
}
