// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::hash::{BuildHasher, RandomState};

use dashu_int::ops::{BitTest, UnsignedAbs};
use proptest::prelude::*;

use super::*;
use crate::test_util::{any_complex, any_exact_number, any_number, any_rational, bits};

/// A real number from text: a literal as Mathematica reads it, or `p/q`.
fn val(s: &str) -> Number {
    match s.split_once('/') {
        Some((p, q)) => {
            Number::from(Rational::new(p.parse().unwrap(), q.parse().unwrap()).unwrap())
        }
        None => s.parse().unwrap_or_else(|e| panic!("{s:?}: {e}")),
    }
}

/// `Complex[re, im]` from text.
fn c(re: &str, im: &str) -> Number {
    Number::complex(val(re), val(im)).unwrap()
}

/// The exact value of a real number.
fn value(n: &Number) -> Rational {
    match n.as_real() {
        Some(x) => x.to_rational(),
        None => n.exact().unwrap().into_owned(),
    }
}

/// The exact value of an `f64`.
fn exact_f64(x: f64) -> Rational {
    Real::from_f64(x).unwrap().to_rational()
}

/// The value of a number as a pair of fractions.
fn values(n: &Number) -> (Rational, Rational) {
    (value(&n.re()), value(&n.im()))
}

/// RFC 0001's normal form.
fn is_normal(n: &Number) -> bool {
    match &n.0 {
        Repr::Integer(_) => true,
        Repr::Rational(r) => !r.is_integer(),
        Repr::Real(_) => true,
        Repr::MachineComplex(m) => {
            valid(m.re) && valid(m.im) && m.re.to_bits() != (-0.0f64).to_bits()
        }
        Repr::Complex(p) => {
            !is_exact_zero(&p.im)
                && !is_machine(&p.re)
                && !is_machine(&p.im)
                && !p.re.is_complex()
                && !p.im.is_complex()
                && is_normal(&p.re)
                && is_normal(&p.im)
        }
    }
}

fn op(a: &Number, b: &Number, op: Op) -> Result<Number, NumError> {
    match op {
        Op::Add => a.checked_add(b),
        Op::Sub => a.checked_sub(b),
        Op::Mul => a.checked_mul(b),
        Op::Div => a.checked_div(b),
    }
}

// --- Fixed cases, from Mathematica 15 --------------------------------------

#[test]
fn construction_matches_mathematica() {
    for (re, im, want) in [
        ("1", "2", "1 + 2*I"),
        ("1", "2.`30", "1 + 2.`30.*I"),
        ("1.", "2.`30", "1. + 2.*I"),
        ("1", "0.", "1. + 0.*I"),
        ("0", "1.`30", "1.`30.*I"),
        ("1.", "0", "1."),
        ("1/2", "-1", "1/2 - I"),
        ("0", "-1/2", "-1/2*I"),
        ("0", "0", "0"),
    ] {
        assert_eq!(c(re, im).to_string(), want, "Complex[{re}, {im}]");
        assert!(is_normal(&c(re, im)), "Complex[{re}, {im}]");
    }
    // Both big parts keep their own precision.
    let z = c("2.`20", "3.`30");
    let digits = |n: Number| n.as_real().unwrap().precision();
    assert_eq!(
        (digits(z.re()), digits(z.im())),
        (
            Precision::from_digits(20.0).unwrap(),
            Precision::from_digits(30.0).unwrap()
        )
    );
    // Complex parts combine as re + im I: Complex[1, I] == 0.
    assert_eq!(Number::complex(Number::ONE, Number::i()), Ok(Number::ZERO));
    assert_eq!(Number::complex(Number::i(), Number::i()), Ok(c("-1", "1")));
    assert_eq!(Number::i(), c("0", "1"));
}

#[test]
fn display_matches_input_form() {
    for (re, im, want) in [
        ("1", "-2", "1 - 2*I"),
        ("-1", "-2", "-1 - 2*I"),
        ("0", "1", "I"),
        ("0", "-1", "-I"),
        ("0", "2", "2*I"),
        ("0", "-2", "-2*I"),
        ("0", "1/2", "I/2"),
        ("0", "3/2", "(3*I)/2"),
        ("0", "-3/2", "(-3*I)/2"),
        ("1/2", "3/2", "1/2 + (3*I)/2"),
        ("1/2", "-3/2", "1/2 - (3*I)/2"),
        ("-1/2", "1/2", "-1/2 + I/2"),
        ("0", "2/3", "(2*I)/3"),
        ("5", "2/3", "5 + (2*I)/3"),
        ("5", "-2/3", "5 - (2*I)/3"),
        ("-5", "-1/3", "-5 - I/3"),
        ("1.", "2.", "1. + 2.*I"),
        ("1.", "-2.", "1. - 2.*I"),
        ("0.", "1.", "0. + 1.*I"),
        ("0.", "-1.", "0. - 1.*I"),
        ("-1.", "0.", "-1. + 0.*I"),
        ("1.5*^20", "2.*^-20", "1.5*^20 + 2.*^-20*I"),
        ("0", "-1.`30", "-1.`30.*I"),
        ("1.`30", "-2", "1.`30. - 2*I"),
        ("-1/3", "-2.`30", "-1/3 - 2.`30.*I"),
        ("0", "2.5`30*^-7", "2.5`30.*^-7*I"),
    ] {
        assert_eq!(c(re, im).to_string(), want, "Complex[{re}, {im}]");
    }
    assert_eq!(
        format!("{:?}", c("1", "1/2")),
        "Complex(Integer(1), Rational(1/2))"
    );
}

#[test]
fn arithmetic_matches_mathematica() {
    let i = |re: &str, im: &str| c(re, im);
    for (a, o, b, want) in [
        (i("1", "2"), Op::Mul, i("3", "-1"), "5 + 5*I"),
        (i("1", "2"), Op::Div, i("3", "4"), "11/25 + (2*I)/25"),
        (i("1.", "2."), Op::Mul, i("3.", "-1."), "5. + 5.*I"),
        (val("2"), Op::Div, i("1", "1"), "1 - I"),
        (i("0", "1"), Op::Div, i("1", "-1"), "-1/2 + I/2"),
        (val("1"), Op::Div, i("0.", "1."), "0. - 1.*I"),
        (i("2", "3"), Op::Sub, i("2", "3"), "0"),
        (i("2.", "3."), Op::Sub, i("2.", "3."), "0. + 0.*I"),
        (i("0", "1"), Op::Mul, i("0", "1"), "-1"),
        (i("1", "2"), Op::Add, i("1", "-2"), "2"),
        (i("1", "2"), Op::Mul, val("1.`30"), "1.`30. + 2.`30.*I"),
        (i("1", "2"), Op::Add, val("1.`30"), "2.`30. + 2*I"),
        (
            val("1.5"),
            Op::Add,
            i("0", "1/3"),
            "1.5 + 0.3333333333333333*I",
        ),
        (i("2.", "0."), Op::Add, val("1"), "3. + 0.*I"),
        (val("0"), Op::Mul, i("1.", "2."), "0. + 0.*I"),
        (val("0"), Op::Mul, i("1", "2.`30"), "0"),
        // Mathematica: 0.44 + 0.07999999999999999*I (the textbook formula);
        // Smith's method gives the correctly rounded imaginary part here.
        (i("1.", "2."), Op::Div, i("3.", "4."), "0.44 + 0.08*I"),
    ] {
        assert_eq!(
            op(&a, &b, o).map(|x| x.to_string()),
            Ok(want.to_string()),
            "{a} {o:?} {b}"
        );
    }
    // (3 + 4.`30 I) (3 - 4 I) == 25.`30 + 0``28.9 I: a big zero.
    let z = c("3", "4.`30").checked_mul(&c("3", "-4")).unwrap();
    assert_eq!(z.re().to_string(), "25.`30.");
    assert!(z.im().is_zero() && !z.im().is_exact());
    // Undefined quotients.
    assert_eq!(
        val("1").checked_div(&c("0.", "0.")),
        Err(NumError::DivisionByZero)
    );
    assert_eq!(
        c("1", "1").checked_div(&Number::ZERO),
        Err(NumError::DivisionByZero)
    );
    assert_eq!(
        val("0").checked_div(&c("0.", "0.")),
        Err(NumError::Indeterminate)
    );
    assert_eq!(-c("1", "-1/2"), c("-1", "1/2"));
    assert_eq!(-c("1.", "-2."), c("-1.", "2."));
}

#[test]
fn parts_match_mathematica() {
    // Rounding, part by part, ties to even.
    assert_eq!(c("1.5", "2.5").floor(), Ok(c("1", "2")));
    assert_eq!(c("-1.5", "-2.5").floor(), Ok(c("-2", "-3")));
    assert_eq!(c("1/2", "-7/3").ceil(), Ok(c("1", "-2")));
    assert_eq!(c("2.5", "3.5").round(), Ok(c("2", "4")));
    assert_eq!(c("-0.5", "1.5").round(), Ok(c("0", "2")));
    assert_eq!(c("1.5`30", "0.25`30").round(), Ok(val("2")));
    // Absolute values: exact when rational.
    assert_eq!(c("3", "4").abs(), Ok(Some(val("5"))));
    assert_eq!(c("3/5", "4/5").abs(), Ok(Some(val("1"))));
    assert_eq!(c("1", "1").abs(), Ok(None));
    assert_eq!(c("1/2", "1").abs(), Ok(None));
    assert_eq!(c("3.", "4.").abs(), Ok(Some(val("5."))));
    assert_eq!(
        c("3", "4.`30").abs().unwrap().unwrap().to_string(),
        "5.`30."
    );
    // Re, Im, Conjugate.
    assert_eq!(
        (c("1/2", "-3").re(), c("1/2", "-3").im()),
        (val("1/2"), val("-3"))
    );
    assert_eq!(
        (val("1.5").re(), val("1.5").im()),
        (val("1.5"), Number::ZERO)
    );
    assert_eq!(c("1/2", "-1/3").conjugate(), c("1/2", "1/3"));
    assert_eq!(c("1.", "0.").conjugate(), c("1.", "0."));
    assert_eq!(val("1.5").conjugate(), val("1.5"));
    // Predicates: a complex number has no sign.
    for z in [c("-1", "0."), c("1", "1"), c("-1.`30", "-1")] {
        assert!(
            z.is_complex() && !z.is_negative() && !z.is_positive() && z.signum().is_none(),
            "{z}"
        );
    }
    assert!(c("1/2", "3").is_exact() && !c("1/2", "2.`30").is_exact() && !c("1.", "2.").is_exact());
    assert!(c("0.", "0.").is_zero() && c("1.", "0.").is_one() && !c("1", "1").is_one());
    assert!(!val("1").is_complex() && !c("1.", "0").is_complex());
}

#[test]
fn order_is_by_real_then_imaginary_part() {
    let want = [
        c("-1", "-1"),
        val("-1"),
        c("0", "-1"),
        val("0"),
        c("0", "1"),
        c("0", "2"),
        c("1/2", "1"),
        c("1", "-1"),
        val("1"),
        c("1", "1"),
        c("1", "2"),
        c("1.", "1."),
        val("2"),
    ];
    let mut got = want.to_vec();
    got.reverse();
    got.sort();
    assert_eq!(got, want);
    // Equal values: exact parts before machine before big.
    assert!(c("1", "1") < c("1", "1.`30") && c("1", "1.`30") < c("1.`30", "1"));
}

/// The textbook formulas need exponents far beyond the operands' sizes; the
/// result must still be the correctly rounded value, found quickly.
#[test]
fn huge_exponent_gaps() {
    let x = val("1.`30*^1000000000");
    let one = Number::ONE;
    // (x + I) (x - I) == x^2 + 1, rounded: x^2.
    let z = c("1.`30*^1000000000", "1")
        .checked_mul(&c("1.`30*^1000000000", "-1"))
        .unwrap();
    assert_eq!(z.re(), x.checked_mul(&x).unwrap());
    assert!(z.im().is_zero() && !z.im().is_exact());
    // 1 / (x + I) == x / (x^2 + 1) - I / (x^2 + 1).
    let z = one.checked_div(&c("1.`30*^1000000000", "1")).unwrap();
    assert_eq!(z.re(), x.recip().unwrap());
    let back = z.im().checked_mul(&x).unwrap().checked_mul(&x).unwrap();
    assert!(
        back.checked_add(&one).unwrap().abs().unwrap().unwrap() < val("1*^-25"),
        "{back}"
    );
    // |x + I| == x, |1 + x I| == x.
    assert_eq!(c("1.`30*^1000000000", "1").abs(), Ok(Some(x.clone())));
    assert_eq!(c("1", "1.`30*^1000000000").abs(), Ok(Some(x.clone())));
    // And tiny parts: (1 + y I)^2 == 1 - y^2 + 2 y I, rounded: 1 + 2 y I.
    let y = val("1.`30*^-1000000000");
    let z = c("1", "1.`30*^-1000000000")
        .checked_mul(&c("1", "1.`30*^-1000000000"))
        .unwrap();
    assert_eq!(z.re(), val("1.`30"));
    assert_eq!(z.im(), y.checked_add(&y).unwrap());
}

/// Machine parts whose products leave the `f64` range are computed exactly
/// and rounded to 53 bits, and then both parts are big reals.
#[test]
fn machine_overflow_gives_big_parts() {
    let z = c("1.*^300", "1.*^300")
        .checked_mul(&c("1.*^300", "1.*^300"))
        .unwrap();
    assert!(is_normal(&z) && z.re().is_zero());
    let (re, im) = (z.re(), z.im());
    assert!(!is_machine(&re) && !is_machine(&im));
    let x = value(&val("1.*^300"));
    let want = Real::from_rational(&(&(&x * &x) + &(&x * &x)), Precision::Machine);
    assert_eq!(im, Number::from(want));
    let z = c("1.*^-300", "1.*^-300")
        .checked_mul(&c("1.*^-300", "-1.*^-300"))
        .unwrap();
    assert!(is_normal(&z) && !is_machine(&z.re()) && z.im().is_zero());
    assert_eq!(
        c("1.*^300", "1.*^300").abs().unwrap().unwrap().to_string(),
        "1.4142135623730952*^300"
    );
}

// --- Properties -------------------------------------------------------------

/// `product` computed from the exact values with fractions, then rounded
/// once, with RFC 0001's rule for each part's precision.
fn reference(x: &[&Number; 4], shape: Shape) -> Number {
    let (re, im, den) = shape.terms();
    Number::complex(reference_part(x, &re, den), reference_part(x, &im, den)).unwrap()
}

fn reference_part(x: &[&Number; 4], t: &[Term; 2], den: &[Term]) -> Number {
    let live = |&(i, j, _): &Term| !(is_exact_zero(x[i]) || is_exact_zero(x[j]));
    let bits = t
        .iter()
        .chain(den)
        .filter(|t| live(t))
        .flat_map(|&(i, j, _)| [big_bits(x[i]), big_bits(x[j])])
        .flatten()
        .min();
    let term = |&(i, j, minus): &Term| {
        let p = &value(x[i]) * &value(x[j]);
        if minus { -p } else { p }
    };
    let mut v = &term(&t[0]) + &term(&t[1]);
    if let [d0, d1] = den {
        v = v.checked_div(&(&term(d0) + &term(d1))).unwrap();
    }
    match bits {
        None => Number::from(v),
        Some(b) => Number::from(Real::from_rational(&v, crate::test_util::bits(b))),
    }
}

/// `2^k`.
fn power_of_two(k: i64) -> Rational {
    let p = Rational::from(Integer::from(2).pow(k.unsigned_abs()).unwrap());
    if k < 0 { p.recip().unwrap() } else { p }
}

/// `floor(log2(r))` for `r > 0`.
fn floor_log2(r: &Rational) -> i64 {
    let len = |n: &Integer| n.ibig().into_owned().unsigned_abs().bit_len() as i64;
    let mut k = len(r.numer()) - len(r.denom());
    while power_of_two(k) > *r {
        k -= 1;
    }
    while power_of_two(k + 1) <= *r {
        k += 1;
    }
    k
}

/// The midpoints between `r > 0`, a value with `bits` significant bits,
/// and its neighbors: whatever rounds to `r` lies between them.
fn midpoints(r: &Rational, bits: u32) -> (Rational, Rational) {
    // r in [2^k, 2^(k+1)): its neighbors are 2^(k - bits + 1) away, or half
    // that below a power of 2.
    let k = floor_log2(r);
    let half = power_of_two(k - i64::from(bits));
    let below = if *r == power_of_two(k) {
        power_of_two(k - i64::from(bits) - 1)
    } else {
        half.clone()
    };
    (r - &below, r + &half)
}

/// Parts that are not machine reals: exact numbers, and big reals of many
/// sizes and precisions, often far apart in size.
fn any_part() -> impl Strategy<Value = Number> {
    prop_oneof![any_exact_number(), Just(Number::ZERO), any_big_part()]
}

/// Big reals of many sizes and precisions.
fn any_big_part() -> impl Strategy<Value = Number> {
    let wide = (any::<i64>(), -4000i64..4000, 2u32..200).prop_map(|(m, e, b)| {
        let two = Rational::from(Integer::from(2).pow(e.unsigned_abs()).unwrap());
        let scale = if e < 0 { two.recip().unwrap() } else { two };
        Number::from(Real::from_rational(
            &(&Rational::from(Integer::from(m)) * &scale),
            bits(b),
        ))
    });
    let fraction = (any_rational(), 2u32..300)
        .prop_map(|(r, b)| Number::from(Real::from_rational(&r, bits(b))));
    prop_oneof![wide, fraction]
}

/// Complex and real numbers (one flat strategy: nested unions of these
/// overflow the stack of debug builds).
fn any_complex_or_real() -> impl Strategy<Value = Number> {
    (any_number(), any_number(), any::<bool>()).prop_map(|(re, im, real)| {
        if real {
            re
        } else {
            Number::complex(re, im).unwrap()
        }
    })
}

/// Machine reals over a range where no product leaves the `f64` range.
fn any_moderate_f64() -> impl Strategy<Value = f64> {
    let moderate = (any::<bool>(), 1.0f64..2.0, -330i32..330)
        .prop_map(|(neg, m, e)| if neg { -m } else { m } * 2f64.powi(e));
    prop_oneof![moderate, Just(0.0), (-50i32..50).prop_map(f64::from)]
}

proptest! {
    /// Exact and big parts: every part is the exact value, rounded once.
    #[test]
    fn products_are_correctly_rounded(a in any_part(), b in any_part(), c in any_part(), d in any_part()) {
        let (x, y) = (Number::complex(a.clone(), b.clone()).unwrap(), Number::complex(c.clone(), d.clone()).unwrap());
        // Two real numbers follow the rules of reals instead.
        prop_assume!(x.is_complex() || y.is_complex());
        let parts = [&a, &b, &c, &d];
        let product = x.checked_mul(&y).unwrap();
        prop_assert!(is_normal(&product));
        prop_assert_eq!(&product, &reference(&parts, Shape::Mul), "{} * {}", x, y);
        let quotient = x.checked_div(&y);
        if y.is_zero() {
            prop_assert!(quotient.is_err());
        } else {
            let quotient = quotient.unwrap();
            prop_assert!(is_normal(&quotient));
            prop_assert_eq!(&quotient, &reference(&parts, Shape::Div), "{} / {}", x, y);
        }
    }

    /// Inexact parts: `|z|` lies within half a unit in the last place of the
    /// exact `sqrt(re^2 + im^2)`.
    #[test]
    fn abs_is_correctly_rounded(a in any_part(), b in any_big_part(), swap in any::<bool>()) {
        let (a, b) = if swap { (b, a) } else { (a, b) };
        let z = Number::complex(a.clone(), b.clone()).unwrap();
        prop_assume!(z.is_complex());
        let got = z.abs().unwrap().unwrap();
        let bits = [&a, &b].into_iter().filter(|n| !is_exact_zero(n)).filter_map(big_bits).min().unwrap();
        prop_assert_eq!(got.as_real().map(|x| x.precision().bits()), Some(bits));
        let (r, a, b) = (value(&got), value(&a), value(&b));
        let square = &(&a * &a) + &(&b * &b);
        if r.is_zero() {
            prop_assert!(square.is_zero());
        } else {
            let (lo, hi) = midpoints(&r, bits);
            prop_assert!(&lo * &lo <= square && square <= &hi * &hi, "|{}| == {}", z, got);
        }
    }

    /// Exact parts: Gaussian-rational arithmetic.
    #[test]
    fn exact_parts_are_gaussian_rationals(a in any_exact_number(), b in any_exact_number(), c in any_exact_number(), d in any_exact_number()) {
        let (x, y) = (Number::complex(a, b).unwrap(), Number::complex(c, d).unwrap());
        let ((p, q), (r, s)) = (values(&x), values(&y));
        let sum = x.checked_add(&y).unwrap();
        prop_assert!(sum.is_exact() && is_normal(&sum));
        prop_assert_eq!(values(&sum), (&p + &r, &q + &s));
        let product = x.checked_mul(&y).unwrap();
        prop_assert!(product.is_exact() && is_normal(&product));
        prop_assert_eq!(values(&product), (&(&p * &r) - &(&q * &s), &(&p * &s) + &(&q * &r)));
        if !y.is_zero() {
            let quotient = x.checked_div(&y).unwrap();
            prop_assert_eq!(quotient.checked_mul(&y).unwrap(), x.clone());
        }
        prop_assert_eq!(x.conjugate().conjugate(), x.clone());
        prop_assert_eq!(x.checked_sub(&x).unwrap(), Number::ZERO);
        let square = x.checked_mul(&x.conjugate()).unwrap();
        let abs = x.abs().unwrap();
        if let Some(abs) = abs {
            prop_assert_eq!(abs.checked_mul(&abs).unwrap(), square);
        }
    }

    /// Machine parts: the textbook formulas, close to the exact value.
    #[test]
    fn machine_parts_are_accurate(a in any_moderate_f64(), b in any_moderate_f64(), c in any_moderate_f64(), d in any_moderate_f64()) {
        let m = |re: f64, im: f64| Number::complex(Number::from(Real::from_f64(re).unwrap()), Number::from(Real::from_f64(im).unwrap())).unwrap();
        let (x, y) = (m(a, b), m(c, d));
        let close = |got: &Number, want: &Rational, scale: f64| {
            let err = (&value(got) - want).abs();
            err <= exact_f64(scale * 8.0 * f64::EPSILON)
        };
        let product = x.checked_mul(&y).unwrap();
        prop_assert!(is_normal(&product) && !product.is_exact());
        let (p, q) = (exact_f64(a), exact_f64(b));
        let (r, s) = (exact_f64(c), exact_f64(d));
        prop_assert!(close(&product.re(), &(&(&p * &r) - &(&q * &s)), (a * c).abs() + (b * d).abs()));
        prop_assert!(close(&product.im(), &(&(&p * &s) + &(&q * &r)), (a * d).abs() + (b * c).abs()));
        if !y.is_zero() {
            let quotient = x.checked_div(&y).unwrap();
            let den = &(&r * &r) + &(&s * &s);
            let scale = 4.0 * a.hypot(b) / c.hypot(d);
            prop_assert!(close(&quotient.re(), &(&(&p * &r) + &(&q * &s)).checked_div(&den).unwrap(), scale));
            prop_assert!(close(&quotient.im(), &(&(&q * &r) - &(&p * &s)).checked_div(&den).unwrap(), scale));
        }
    }

    /// Negation, conjugation and real arithmetic agree with the parts.
    #[test]
    fn sums_are_part_by_part(x in any_complex(), y in any_complex()) {
        prop_assert!(is_normal(&x));
        let sum = x.checked_add(&y).unwrap();
        prop_assert!(is_normal(&sum));
        let want = Number::complex(x.re().checked_add(&y.re()).unwrap(), x.im().checked_add(&y.im()).unwrap()).unwrap();
        prop_assert_eq!(&sum, &want);
        prop_assert_eq!(-&x, Number::complex(-x.re(), -x.im()).unwrap());
        prop_assert_eq!(x.conjugate(), Number::complex(x.re(), -x.im()).unwrap());
    }

    /// `Ord`, `==` and `Hash` agree, and the order is by parts.
    #[test]
    fn order_agrees_with_equality(x in any_complex_or_real(), y in any_complex_or_real()) {
        let want = x.re().cmp(&y.re()).then_with(|| x.im().cmp(&y.im()));
        prop_assert_eq!(x.cmp(&y), want);
        prop_assert_eq!(x.cmp(&y).is_eq(), x == y);
        prop_assert_eq!(y.cmp(&x), x.cmp(&y).reverse());
        if x == y {
            let h = RandomState::new();
            prop_assert_eq!(h.hash_one(&x), h.hash_one(&y));
        }
    }
}

// --- Powers (step 2c), from Mathematica 15 ---------------------------------

fn pow(base: &Number, exp: &Number) -> Result<Option<String>, NumError> {
    base.pow(exp).map(|x| x.map(|x| x.to_string()))
}

#[test]
fn exact_powers_match_mathematica() {
    let ten30 = Number::from(Integer::from(10).pow(30).unwrap());
    let ten30_1 = ten30.checked_add(&Number::ONE).unwrap();
    for (base, exp, want) in [
        (c("0", "1"), ten30.clone(), Some("1")),
        (c("0", "1"), ten30_1, Some("I")),
        (c("0", "-1"), val("-3"), Some("-I")),
        (c("1", "1"), val("10"), Some("32*I")),
        (c("1", "2"), val("-2"), Some("-3/25 - (4*I)/25")),
        (c("1/2", "1/3"), val("3"), Some("-1/24 + (23*I)/108")),
        (c("1", "1"), val("0"), Some("1")),
        (c("3", "4"), val("1/2"), Some("2 + I")),
        (c("3", "4"), val("3/2"), Some("2 + 11*I")),
        (c("3", "4"), val("-3/2"), Some("2/125 - (11*I)/125")),
        (val("-4"), val("-1/2"), Some("-1/2*I")),
        (val("-1"), val("3/2"), Some("-I")),
        (val("-9/4"), val("1/2"), Some("(3*I)/2")),
        (val("-4"), val("3/2"), Some("-8*I")),
        (val("-2"), val("1/2"), None), // I Sqrt[2]
        (val("-8"), val("1/2"), None), // 2 I Sqrt[2]
        (c("0", "8"), val("1/2"), Some("2 + 2*I")),
        (c("-3", "4"), val("1/2"), Some("1 + 2*I")),
        (c("-3", "-4"), val("1/2"), Some("1 - 2*I")),
        (c("-5", "12"), val("1/2"), Some("2 + 3*I")),
        (c("0", "2"), val("1/2"), Some("1 + I")),
        (c("0", "-2"), val("1/2"), Some("1 - I")),
        (c("0", "1"), val("1/2"), None), // (-1)^(1/4)
        (c("2", "11"), val("1/3"), Some("2 + I")),
        (c("2", "11"), val("2/3"), Some("3 + 4*I")),
        (c("2", "11"), val("4/3"), Some("-7 + 24*I")),
        (c("2", "11"), val("-1/3"), Some("2/5 - I/5")),
        (c("2", "-11"), val("1/3"), Some("2 - I")),
        (c("1/4", "11/8"), val("1/3"), Some("1 + I/2")),
        (c("-7", "24"), val("1/4"), Some("2 + I")),
        (c("-2", "-11"), val("1/3"), None), // -2 - I is not the principal root
        (c("-3", "4"), val("1/4"), None),
        (c("2", "11"), val("1/6"), None),
        (c("3", "4"), val("1/3"), None),
        (c("6", "8"), val("1/3"), None),
        (c("1", "-1"), val("1/3"), None),
        (val("-4"), val("1/4"), None), // (-1)^(1/4) Sqrt[2] in Mathematica
        (
            c(
                "794084087494588387067072916614836612967689596",
                "569034317876842533028482493506572850080796204",
            ),
            val("1/5"),
            Some("987654321 + 123456789*I"),
        ),
        (
            c(
                "-611603000000000000000000000020154281000000000000000000000220710420000000000000000000000304632999999999999999999999987206519999999999999999999999888798279999999999999999999999620874399999999999999999999999517448",
                "1205811300000000000000000000060849817000000000000000000001283596440000000000000000000014698831000000000000000000000098749140000000000000000000000389061960000000000000000000000831140800000000000000000000000740536",
            ),
            val("1/7"),
            Some("1000000000000000000000000000007 + 300000000000000000000000000001*I"),
        ),
        (val("2"), c("0", "1"), None), // 2^I
        (c("1", "1"), c("1", "1"), None),
        (val("0"), c("1", "1"), Some("0")),
        (val("1"), c("0", "1"), Some("1")),
        (val("-8"), val("1/3"), None),
    ] {
        assert_eq!(
            pow(&base, &exp),
            Ok(want.map(String::from)),
            "({base})^({exp})"
        );
    }
    // Undefined and too large.
    assert_eq!(val("0").pow(&c("0", "1")), Err(NumError::Indeterminate));
    assert_eq!(val("0").pow(&c("-1", "1")), Err(NumError::DivisionByZero));
    assert_eq!(val("0").pow(&c("0.", "1.")), Err(NumError::Indeterminate));
    assert_eq!(c("0.", "0.").pow(&val("-1")), Err(NumError::DivisionByZero));
    assert_eq!(c("0.", "0.").pow(&val("0")), Err(NumError::Indeterminate));
    assert_eq!(c("1", "1").pow(&ten30), Err(NumError::Overflow));
}

#[test]
fn inexact_powers_match_mathematica() {
    for (base, exp, want) in [
        (val("-4."), "1/2", "0. + 2.*I"),
        (val("-1."), "1/2", "0. + 1.*I"),
        (val("-4."), "3/2", "0. - 8.*I"),
        (val("-4.`30"), "1/2", "2.`30.*I"),
        (c("3.", "4."), "1/2", "2. + 1.*I"),
        (
            c("0.", "1."),
            "1/2",
            "0.7071067811865476 + 0.7071067811865475*I",
        ),
        // Mathematica: 1.0000000000000002 + 2.*I (through Log and Exp).
        (c("-3.", "4."), "1/2", "1. + 2.*I"),
        (c("1.", "1."), "2", "0. + 2.*I"),
        (c("0.", "2."), "2", "-4. + 0.*I"),
        (c("1.1", "2.3"), "2", "-4.079999999999999 + 5.06*I"),
        (c("1.", "1."), "0", "1. + 0.*I"),
        (c("0", "2.`30"), "2", "-4.`30."),
        (c("1", "2.`30"), "2", "-3.`30. + 4.`30.*I"),
        // Mathematica: 0.2`29.85 - 0.3999999999999999999999999999999...`30.4 I.
        (c("1.`30", "2"), "-1", "0.2`30. - 0.4`30.*I"),
        (
            c("0.", "1."),
            "1000000000000000000000000000000",
            "1. + 0.*I",
        ),
    ] {
        assert_eq!(
            pow(&base, &val(exp)),
            Ok(Some(want.to_string())),
            "({base})^({exp})"
        );
    }
    // (1.`30 + 1.`30 I)^2 == 0``29.4 + 2.`29.7 I: a big zero part.
    let z = c("1.`30", "1.`30").pow(&val("2")).unwrap().unwrap();
    assert!(
        z.re().is_zero() && !z.re().is_exact() && z.im() == val("2.`30"),
        "{z}"
    );
    // z^0 keeps a big z's precision.
    let z = c("1.`30", "1").pow(&val("0")).unwrap().unwrap();
    assert!(
        z.re() == val("1.`30") && z.im().is_zero() && !z.im().is_exact(),
        "{z}"
    );
    // Out of the machine range: the exact value rounded to 53 bits, as big
    // reals (Mathematica: 2.862...*^406 + 1.739...*^403 I).
    let z = c("1.1", "2.3").pow(&val("1000")).unwrap().unwrap();
    assert!(is_normal(&z) && !is_machine(&z.re()) && !is_machine(&z.im()));
    assert!(
        z.re().to_string().starts_with("2.86205675209969") && z.re().to_string().ends_with("*^406"),
        "{z}"
    );
}

#[test]
fn powers_with_huge_exponent_gaps() {
    let x = val("1.`30*^1000000000");
    // (x + I)^2 == x^2 - 1 + 2 x I, rounded: x^2 + 2 x I.
    let z = c("1.`30*^1000000000", "1").pow(&val("2")).unwrap().unwrap();
    assert_eq!(z.re(), x.checked_mul(&x).unwrap());
    assert_eq!(z.im(), x.checked_add(&x).unwrap());
    // (x + I)^-1 == 1/(x + I), the quotient.
    let z = c("1.`30*^1000000000", "1")
        .pow(&val("-1"))
        .unwrap()
        .unwrap();
    assert_eq!(
        z,
        Number::ONE
            .checked_div(&c("1.`30*^1000000000", "1"))
            .unwrap()
    );
    // sqrt(x + I) == sqrt(x) + I / (2 sqrt(x)), rounded: sqrt(x) has no
    // exact value, so the tiny correction to the real part cannot matter.
    let z = c("1.`30*^1000000000", "1")
        .pow(&val("1/2"))
        .unwrap()
        .unwrap();
    let root = x.pow(&val("1/2")).unwrap().unwrap();
    assert_eq!(z.re(), root);
    let back = z
        .im()
        .checked_mul(&root)
        .unwrap()
        .checked_mul(&val("2"))
        .unwrap();
    assert!(
        back.checked_sub(&Number::ONE)
            .unwrap()
            .abs()
            .unwrap()
            .unwrap()
            < val("1*^-25"),
        "{back}"
    );
    // sqrt(1 + y I) == 1 + y/2 I for a tiny y.
    let z = c("1", "1.`30*^-1000000000")
        .pow(&val("1/2"))
        .unwrap()
        .unwrap();
    assert_eq!(z, c("1.`30", "5.`30*^-1000000001"));
}

proptest! {
    /// Integer powers of complex numbers with big parts: each part is the
    /// exact value rounded once.
    #[test]
    fn integer_powers_are_correctly_rounded(a in any_part(), b in any_big_part(), swap in any::<bool>(), n in -24i64..24) {
        let (a, b) = if swap { (b, a) } else { (a, b) };
        let z = Number::complex(a.clone(), b.clone()).unwrap();
        prop_assume!(z.is_complex() && n != 0 && !(z.is_zero() && n < 0));
        let got = z.pow(&val(&n.to_string())).unwrap().unwrap();
        prop_assert!(is_normal(&got));
        // The exact power, not reduced (reducing it costs more than the
        // power), rounded once.
        let raw = crate::gaussian::pow_raw(&value(&a), &value(&b), &Integer::from(n)).unwrap();
        let bits = [&a, &b].into_iter().filter_map(big_bits).min().unwrap();
        let at = |v: &dashu_int::IBig| Number::from(crate::real::ratio_rounded(v.clone(), &raw.den, crate::test_util::bits(bits)).unwrap());
        let want = if is_exact_zero(&a) {
            // (b I)^n = b^n I^n: real for even n, imaginary for odd n, the
            // other part an exact 0.
            if n % 2 == 0 {
                at(&raw.re)
            } else {
                Number::complex(Number::ZERO, at(&raw.im)).unwrap()
            }
        } else {
            Number::complex(at(&raw.re), at(&raw.im)).unwrap()
        };
        prop_assert_eq!(&got, &want, "({})^{}", z, n);
    }

    /// Square roots of complex numbers with big parts: each part lies within
    /// half a unit in the last place of the exact root, checked with exact
    /// arithmetic: x^2 == (|z| + a)/2 and y^2 == (|z| - a)/2.
    #[test]
    fn square_roots_are_correctly_rounded(a in any_part(), b in any_big_part(), swap in any::<bool>()) {
        let (a, b) = if swap { (b, a) } else { (a, b) };
        let z = Number::complex(a.clone(), b.clone()).unwrap();
        prop_assume!(z.is_complex() && !b.is_zero() && !(is_exact_zero(&a) && swap));
        let w = z.pow(&val("1/2")).unwrap().unwrap();
        prop_assert!(is_normal(&w));
        let bits = [&a, &b].into_iter().filter_map(big_bits).min().unwrap();
        let (a, b) = (value(&a), value(&b));
        let norm = &(&a * &a) + &(&b * &b);
        // m^2 <= (s + c)/2 <=> 2 m^2 - c <= s <=> (2 m^2 - c)^2 <= norm when
        // 2 m^2 - c >= 0, for s = sqrt(norm).
        let below = |m: &Rational, c: &Rational| {
            let t = &(&(m * m) * &Rational::from(Integer::from(2))) - c;
            t.is_negative() || &t * &t <= norm
        };
        let above = |m: &Rational, c: &Rational| {
            let t = &(&(m * m) * &Rational::from(Integer::from(2))) - c;
            !t.is_negative() && norm <= &t * &t
        };
        for (part, c) in [(w.re(), a.clone()), (w.im(), -&a)] {
            prop_assert_eq!(part.as_real().map(|x| x.precision().bits()), Some(bits));
            let r = value(&part).abs();
            prop_assert!(!r.is_zero(), "sqrt({}) == {}", z, w);
            let (lo, hi) = midpoints(&r, bits);
            prop_assert!(below(&lo, &c) && above(&hi, &c), "sqrt({}) == {}", z, w);
        }
        prop_assert!(!w.re().is_negative());
        prop_assert_eq!(w.im().is_negative(), b.is_negative());
    }

    /// Exact powers: the laws of exponents, and square roots of squares.
    #[test]
    fn exact_powers_obey_the_laws(a in any_rational(), b in any_rational(), m in -6i64..6, n in -6i64..6) {
        let z = Number::complex(Number::from(a), Number::from(b)).unwrap();
        prop_assume!(!z.is_zero());
        let p = |x: &Number, k: i64| x.pow(&val(&k.to_string())).unwrap().unwrap();
        prop_assert_eq!(p(&p(&z, m), n), p(&z, m * n));
        prop_assert_eq!(p(&z, m).checked_mul(&p(&z, n)).unwrap(), p(&z, m + n));
        // The principal root of w^2 is w or -w, whichever has Re > 0 (or
        // Re == 0 and Im > 0).
        let square = p(&z, 2);
        let root = square.pow(&val("1/2")).unwrap().unwrap();
        let principal = if z.re().is_negative() || (z.re().is_zero() && z.im().is_negative()) { -&z } else { z.clone() };
        prop_assert_eq!(&root, &principal);
        prop_assert_eq!(square.pow(&val("3/2")).unwrap().unwrap(), p(&principal, 3));
    }

    /// Machine powers: the standard formulas, close to the exact value.
    #[test]
    fn machine_powers_are_accurate(a in any_moderate_f64(), b in any_moderate_f64(), n in -8i64..8) {
        let z = Number::complex(Number::from(Real::from_f64(a).unwrap()), Number::from(Real::from_f64(b).unwrap())).unwrap();
        prop_assume!(!z.is_zero() && (a.abs() + b.abs()).log2().abs() * 8.0 < 900.0);
        let got = z.pow(&val(&n.to_string())).unwrap().unwrap();
        prop_assert!(is_normal(&got) && !got.is_exact());
        let (re, im) = crate::gaussian::pow(&exact_f64(a), &exact_f64(b), &Integer::from(n)).unwrap();
        // Normwise: |error| <= 4 |n| eps |z^n| (bounded by |re| + |im|).
        let scale = &(re.abs() + im.abs()) * &exact_f64(4.0 * (n.unsigned_abs() as f64 + 1.0) * f64::EPSILON);
        prop_assert!((&value(&got.re()) - &re).abs() <= scale && (&value(&got.im()) - &im).abs() <= scale, "({})^{} == {}", z, n, got);
        // Square roots: w^2 is z, to a few units in the last place of |z|.
        let w = z.pow(&val("1/2")).unwrap().unwrap();
        let (x, y) = (value(&w.re()), value(&w.im()));
        let (sa, sb) = (exact_f64(a), exact_f64(b));
        let tol = &(sa.abs() + sb.abs()) * &exact_f64(8.0 * f64::EPSILON);
        prop_assert!((&(&(&x * &x) - &(&y * &y)) - &sa).abs() <= tol && (&(&(&x * &y) * &Rational::from(Integer::from(2))) - &sb).abs() <= tol, "sqrt({}) == {}", z, w);
        prop_assert!(!x.is_negative());
    }
}

// --- Products with three big multiplications ---------------------------------

/// A big real `±m 2^e` with an odd significand of `size` bits, at a
/// precision that holds it exactly.
fn big_real(words: &[u64], negative: bool, size: u32, e: i64) -> Number {
    let size = size as usize;
    let m = words.iter().fold(dashu_int::UBig::ZERO, |m, &w| {
        (m << 64) | dashu_int::UBig::from(w)
    });
    // The low `size` bits, with the top and the bottom bit set.
    let m = (m & ((dashu_int::UBig::ONE << size) - dashu_int::UBig::ONE))
        | (dashu_int::UBig::ONE << (size - 1))
        | dashu_int::UBig::ONE;
    let m = dashu_int::IBig::from(m);
    let m = Integer::from_ibig(if negative { -m } else { m });
    let two = Rational::from(Integer::from(2).pow(e.unsigned_abs()).unwrap());
    let scale = if e < 0 { two.recip().unwrap() } else { two };
    let r = &Rational::from(m) * &scale;
    Number::from(Real::from_rational(&r, bits(size as u32)))
}

fn any_big_real() -> impl Strategy<Value = Number> {
    (
        proptest::collection::vec(any::<u64>(), 80..100),
        any::<bool>(),
        512u32..6000,
        // Mostly close exponents, sometimes far apart (then the sums would
        // be large and the four-product formula is used).
        prop_oneof![9 => -64i64..64, 1 => -100_000i64..100_000],
    )
        .prop_map(|(words, negative, size, e)| big_real(&words, negative, size, e))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn three_product_formula_matches_four(
        a in any_big_real(),
        b in any_big_real(),
        c in any_big_real(),
        d in any_big_real(),
    ) {
        let x = [&a, &b, &c, &d];
        let (re, im, den) = Shape::Mul.terms();
        let expected = from_parts(part(&x, &re, den, None)?, part(&x, &im, den, None)?);
        prop_assert_eq!(product(&x, Shape::Mul)?, expected);
    }
}

#[test]
fn three_product_formula_is_used() {
    let words = [0x9e37_79b9_7f4a_7c15u64; 80];
    let x = [5000, 4500, 4800, 4096].map(|size| big_real(&words, false, size, 0));
    let e = x.each_ref().map(exact);
    assert!(real::complex_product([&e[0], &e[1], &e[2], &e[3]], bits(4096)).is_some());
    // Parts far apart: the sums would be huge.
    let far = big_real(&words, false, 4096, 1 << 20);
    let f = exact(&far);
    assert!(real::complex_product([&f, &e[1], &e[2], &e[3]], bits(4096)).is_none());
}
