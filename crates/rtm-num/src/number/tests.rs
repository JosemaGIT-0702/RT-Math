// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::hash::{BuildHasher, RandomState};

use proptest::prelude::*;

use super::*;
use crate::Precision;
use crate::test_util::{any_exact_number, any_integer, any_number, any_rational, any_real};

/// RFC 0001: never a fraction with denominator 1; a complex number in
/// normal form (no exact 0 imaginary part, no machine part in a boxed one,
/// each part canonical).
fn is_canonical(x: &Number) -> bool {
    match &x.0 {
        Repr::Integer(_) => true,
        Repr::Rational(r) => !r.is_integer(),
        Repr::Real(_) | Repr::MachineComplex(_) => true,
        Repr::Complex(_) => {
            let (re, im) = (x.re(), x.im());
            let machine = |n: &Number| n.as_real().is_some_and(Real::is_machine);
            !(im.is_exact() && im.is_zero())
                && !machine(&re)
                && !machine(&im)
                && !re.is_complex()
                && !im.is_complex()
                && is_canonical(&re)
                && is_canonical(&im)
        }
    }
}

fn add(a: &Number, b: &Number) -> Number {
    a.checked_add(b).unwrap()
}

fn sub(a: &Number, b: &Number) -> Number {
    a.checked_sub(b).unwrap()
}

fn mul(a: &Number, b: &Number) -> Number {
    a.checked_mul(b).unwrap()
}

/// A number literal, read as Mathematica reads it.
fn num(s: &str) -> Number {
    s.parse().unwrap_or_else(|e| panic!("{s:?}: {e}"))
}

fn int(n: i64) -> Number {
    Number::from(n)
}

/// `n/d` from machine integers.
fn q(n: i64, d: i64) -> Number {
    Number::from(Rational::new(Integer::from(n), Integer::from(d)).unwrap())
}

/// `10^n`, an exponent far beyond any computable power.
fn ten_to(n: u64) -> Number {
    Number::from(Integer::from(10).pow(n).unwrap())
}

// --- Fixed cases -----------------------------------------------------------

#[test]
fn whole_results_become_integers() {
    let one = add(&q(1, 2), &q(1, 2));
    assert_eq!(one.as_integer(), Some(&Integer::ONE));
    assert_eq!(one.as_rational(), None);
    assert_eq!(mul(&int(2), &q(1, 2)), Number::ONE);
    assert_eq!(sub(&q(1, 3), &q(1, 3)), Number::ZERO);
    assert_eq!(q(4, 2), int(2));
    assert_eq!(int(6).checked_div(&int(3)), Ok(int(2)));
    assert_eq!(int(1).checked_div(&q(1, 2)), Ok(int(2)));
    assert_eq!(add(&int(1), &q(1, 2)), q(3, 2));
    assert_eq!(
        q(1, 2).as_rational().map(Rational::denom),
        Some(&Integer::from(2))
    );
}

#[test]
fn undefined_results_are_errors() {
    assert_eq!(int(1).checked_div(&int(0)), Err(NumError::DivisionByZero));
    assert_eq!(int(0).checked_div(&int(0)), Err(NumError::Indeterminate));
    assert_eq!(q(1, 2).checked_div(&int(0)), Err(NumError::DivisionByZero));
    assert_eq!(int(0).recip(), Err(NumError::DivisionByZero));
    assert_eq!(int(0).pow(&int(0)), Err(NumError::Indeterminate));
    assert_eq!(int(0).pow(&int(-1)), Err(NumError::DivisionByZero));
    assert_eq!(int(0).pow(&q(-1, 2)), Err(NumError::DivisionByZero));
}

#[test]
fn powers_match_mathematica() {
    // Values from Mathematica; `None` where it keeps the power symbolic.
    let table = [
        (int(4), q(1, 2), Some(int(2))),
        (int(8), q(2, 3), Some(int(4))),
        (q(4, 9), q(1, 2), Some(q(2, 3))),
        (q(4, 9), q(-3, 2), Some(q(27, 8))),
        (q(1, 27), q(1, 3), Some(q(1, 3))),
        (int(2), q(1, 2), None),  // Sqrt[2]
        (int(12), q(1, 2), None), // 2 Sqrt[3]: needs factorization
        (int(-8), q(1, 3), None), // 2 (-1)^(1/3): complex principal root
        (
            int(-4),
            q(1, 2),
            Some(Number::complex(int(0), int(2)).unwrap()),
        ),
        (int(-8), q(2, 3), None), // 4 (-1)^(2/3)
        (int(-1), q(1, 2), Some(Number::i())),
        (int(-2), q(1, 2), None), // I Sqrt[2]
        (int(0), q(1, 2), Some(int(0))),
        (int(1), q(1, 3), Some(int(1))),
        (q(1, 2), int(0), Some(int(1))), // found by the random tests: once gave 1/1
        (q(1, 2), int(-2), Some(int(4))),
        (q(-1, 2), int(-3), Some(int(-8))),
        (int(-1), ten_to(30), Some(int(1))),
        (int(-1), add(&ten_to(30), &int(1)), Some(int(-1))),
        (int(0), ten_to(30), Some(int(0))),
        (int(1), -ten_to(30), Some(int(1))),
    ];
    for (base, exp, want) in table {
        assert_eq!(base.pow(&exp), Ok(want.clone()), "{base}^({exp})");
    }
}

#[test]
fn powers_beyond_memory() {
    let huge = Number::from(Integer::from(2).pow(70).unwrap());
    assert_eq!(int(2).pow(&huge), Err(NumError::Overflow));
    assert_eq!(q(1, 2).pow(&-&huge), Err(NumError::Overflow));
    // A root of degree 2^70: only 0 and 1 have exact ones.
    let tiny = huge.recip().unwrap();
    assert_eq!(int(2).pow(&tiny), Ok(None));
    assert_eq!(int(1).pow(&tiny), Ok(Some(int(1))));
    assert_eq!(int(0).pow(&tiny), Ok(Some(int(0))));
}

#[test]
fn order_and_printing() {
    assert!(q(-3, 2) < int(-1) && int(-1) < q(1, 2) && q(1, 2) < int(1));
    assert_eq!(q(-1, 3).to_string(), "-1/3");
    assert_eq!(int(5).to_string(), "5");
    assert_eq!(format!("{:?}", q(1, 3)), "Rational(1/3)");
    assert_eq!(format!("{:?}", q(6, 3)), "Integer(2)");
}

// --- Reals in Number ----------------------------------------------------------

#[test]
fn literals_match_mathematica() {
    for (text, want) in [
        ("15", int(15)),
        ("-15", int(-15)),
        ("+7", int(7)),
        ("15*^3", int(15000)),
        ("15*^-3", q(3, 200)),
        ("15*^+3", int(15000)),
        ("16^^ff", int(255)),
        ("16^^FF", int(255)),
        ("-16^^ff", int(-255)),
        ("16^^ff*^2", int(65280)),
        ("16^^ff*^-1", q(255, 16)),
        ("2^^101*^3", int(40)),
        ("0*^-99999999999999999999999", int(0)),
    ] {
        assert_eq!(num(text), want, "{text}");
    }
    let real = |s: &str, radix| Number::from(Real::from_str_radix(s, radix).unwrap());
    for (text, want) in [
        ("1.5", real("1.5", 10)),
        ("-1.5`30*^2", real("-1.5`30*^2", 10)),
        ("15`", real("15.", 10)),
        ("36^^z.z", real("z.z", 36)),
        ("16^^ff`3", real("ff`3", 16)),
        ("-2^^1.1`10", real("-1.1`10", 2)),
    ] {
        assert_eq!(num(text), want, "{text}");
    }
    use ParseNumberError::{Empty, InvalidDigit, InvalidPrecision, InvalidRadix, OutOfRange};
    for (text, error) in [
        ("", Empty),
        ("-", Empty),
        ("^^1", Empty),
        ("16^^", Empty),
        ("1*^", Empty),
        ("16^^-ff", InvalidDigit),
        ("x^^1", InvalidDigit),
        ("1/2", InvalidDigit),
        ("1e5", InvalidDigit),
        ("--1", InvalidDigit),
        ("1^^1", InvalidRadix(1)),
        ("37^^1", InvalidRadix(37)),
        ("99999999999^^1", InvalidRadix(u32::MAX)),
        ("1*^99999999999999999999999", OutOfRange),
        ("16^^ff``3", InvalidPrecision),
    ] {
        assert_eq!(text.parse::<Number>(), Err(error), "{text:?}");
    }
}

#[test]
fn mixed_arithmetic_matches_mathematica() {
    assert_eq!(add(&num("1.5"), &q(1, 3)), num("1.8333333333333333"));
    assert_eq!(add(&int(0), &num("1.5")), num("1.5"));
    assert_eq!(mul(&int(0), &num("1.5")), num("0."));
    assert_eq!(sub(&num("1.5"), &q(1, 2)), num("1."));
    assert_eq!(sub(&q(1, 2), &num("1.5")), num("-1."));
    assert_eq!(mul(&q(1, 3), &num("3`30")), num("1`30"));
    assert_eq!(
        add(&num("1`30"), &q(1, 3)),
        Number::from(Real::from_rational(
            &Rational::new(Integer::from(4), Integer::from(3)).unwrap(),
            Precision::from_digits(30.0).unwrap()
        ))
    );
    // Machine overflow: a 53-bit big real.
    assert_eq!(add(&ten_to(400), &num("1.")).to_string(), "1.`15.9*^400");
    assert_eq!(
        num("1.").checked_div(&int(0)),
        Err(NumError::DivisionByZero)
    );
    assert_eq!(
        int(1).checked_div(&num("0.")),
        Err(NumError::DivisionByZero)
    );
    assert_eq!(int(0).checked_div(&num("0.")), Err(NumError::Indeterminate));
    assert_eq!(num("0.").checked_div(&int(0)), Err(NumError::Indeterminate));
    assert_eq!(num("4.").recip(), Ok(num("0.25")));
    // Values, and identities only for exact numbers.
    assert!(num("0.").is_zero() && !num("0.").is_exact());
    assert!(num("1.`30").is_one() && num("1").is_one() && !num("1.5").is_one());
    assert_eq!(-num("1.5"), num("-1.5"));
    assert_eq!(num("-1.5").abs(), Ok(Some(num("1.5"))));
}

#[test]
fn powers_with_reals_match_mathematica() {
    for (base, exp, want) in [
        ("1.5", "0", Some("1.")),
        ("0.", "2", Some("0.")),
        ("1.5", "3", Some("3.375")),
        ("2.", "1/2", Some("1.4142135623730951")),
        ("4.", "1/2", Some("2.")),
        ("-2.", "2", Some("4.")),
        ("2", "0.5", Some("1.4142135623730951")),
        ("2.", "2.", Some("4.")),
        // Complex results: see number/elementary/tests.rs.
    ] {
        let exp = match exp.split_once('/') {
            Some((n, d)) => q(n.parse().unwrap(), d.parse().unwrap()),
            None => num(exp),
        };
        assert_eq!(num(base).pow(&exp), Ok(want.map(num)), "{base}^{exp}");
    }
    assert_eq!(num("0.").pow(&int(0)), Err(NumError::Indeterminate));
    assert_eq!(int(0).pow(&num("0.")), Err(NumError::Indeterminate));
    assert_eq!(num("0.").pow(&int(-1)), Err(NumError::DivisionByZero));
    assert_eq!(int(0).pow(&num("-1.5")), Err(NumError::DivisionByZero));
}

#[test]
fn rounding_to_integers() {
    let i = |n: i64| Number::from(Integer::from(n));
    for (x, floor, ceil, round) in [
        (num("2.5"), i(2), i(3), i(2)),
        (num("-2.5"), i(-3), i(-2), i(-2)),
        (q(5, 2), i(2), i(3), i(2)),
        (q(-7, 2), i(-4), i(-3), i(-4)),
        (int(-3), i(-3), i(-3), i(-3)),
        (num("1.5`30"), i(1), i(2), i(2)),
    ] {
        assert_eq!(
            (x.floor(), x.ceil(), x.round()),
            (Ok(floor), Ok(ceil), Ok(round)),
            "{x}"
        );
    }
}

#[test]
fn order_across_types() {
    // RFC 0001: by value, then exact, machine, big by precision. Mathematica
    // puts 0.5 before 1/2 but 1 before 1.; RT-Math always puts exact first.
    let mut v = vec![
        num("1.`30"),
        num("1."),
        int(1),
        num("0.5"),
        q(1, 2),
        num("1.`20"),
        q(1, 3),
        num("0.3333333333333333"),
    ];
    v.sort();
    let want = [
        num("0.3333333333333333"),
        q(1, 3),
        q(1, 2),
        num("0.5"),
        int(1),
        num("1."),
        num("1.`20"),
        num("1.`30"),
    ];
    assert_eq!(v, want);
    // Both directions of every exact-real tie.
    for (exact, real) in [
        (q(1, 2), num("0.5")),
        (int(1), num("1.")),
        (int(1), num("1.`30")),
        (int(0), num("0.")),
    ] {
        assert_eq!(exact.cmp(&real), Ordering::Less, "{exact} {real}");
        assert_eq!(real.cmp(&exact), Ordering::Greater, "{real} {exact}");
    }
}

// --- Random tests against Rational arithmetic --------------------------------

proptest! {
    #[test]
    fn arithmetic_matches_rational(a in any_exact_number(), b in any_exact_number()) {
        let (ra, rb) = (a.rational().into_owned(), b.rational().into_owned());
        for (got, want) in [
            (add(&a, &b), &ra + &rb),
            (sub(&a, &b), &ra - &rb),
            (mul(&a, &b), &ra * &rb),
            (-&a, -&ra),
            (a.abs().unwrap().unwrap(), ra.abs()),
        ] {
            prop_assert!(is_canonical(&got));
            prop_assert_eq!(got.rational().into_owned(), want);
        }
        let quotient = a.checked_div(&b);
        prop_assert_eq!(quotient.clone().map(|x| x.rational().into_owned()), ra.checked_div(&rb));
        if let Ok(x) = quotient {
            prop_assert!(is_canonical(&x));
        }
    }

    #[test]
    fn integer_powers_match_rational(a in any_exact_number(), e in -12i64..12) {
        let got = a.pow(&int(e));
        let ra = a.rational().into_owned();
        let want = if e >= 0 {
            ra.pow(e as u64)
        } else {
            ra.recip().and_then(|r| r.pow(e.unsigned_abs()))
        };
        prop_assert_eq!(got.clone().map(|x| x.map(|x| x.rational().into_owned())), want.map(Some));
        if let Ok(Some(x)) = got {
            prop_assert!(is_canonical(&x));
        }
    }

    #[test]
    fn exact_roots_are_found(r in any_rational(), q in 2i64..6, p in -6i64..6) {
        // (|r|^q)^(p/q) == |r|^p
        let r = r.abs();
        prop_assume!(!(r.is_zero() && p <= 0));
        let base = Number::from(r.pow(q as u64).unwrap());
        let exp = Number::from(Rational::new(Integer::from(p), Integer::from(q)).unwrap());
        let want = Number::from(r).pow(&int(p)).unwrap();
        prop_assert_eq!(base.pow(&exp), Ok(want));
    }

    #[test]
    fn inexact_roots_stay_symbolic(r in any_rational(), q in 2i64..6) {
        prop_assume!(!r.is_zero());
        let exp = Number::from(Rational::new(Integer::ONE, Integer::from(q)).unwrap());
        let r_to_q = r.abs().pow(q as u64).unwrap();
        // 2 is not the q-th power of any rational, so neither is 2*|r|^q.
        let not_a_power = Number::from(Rational::from(2) * &r_to_q);
        prop_assert_eq!(not_a_power.pow(&exp), Ok(None));
        // Fractional powers of negative numbers are complex: exact square
        // roots (I |r|), the others wait for Gaussian factorization.
        let want = (q == 2).then(|| Number::complex(int(0), Number::from(r.abs())).unwrap());
        prop_assert_eq!((-Number::from(r_to_q)).pow(&exp), Ok(want));
    }

    #[test]
    fn order_matches_rational(a in any_exact_number(), b in any_exact_number()) {
        prop_assert_eq!(a.cmp(&b), a.rational().cmp(&b.rational()));
        prop_assert_eq!(a.signum(), Some(a.cmp(&Number::ZERO) as i32));
    }

    /// RFC 0001's order across all types: by exact value, then exact,
    /// machine, big by precision; and `Equal` exactly when `==`.
    #[test]
    fn order_across_all_types(a in any_number(), b in any_number()) {
        let value = |x: &Number| x.as_real().map_or_else(|| x.rational().into_owned(), Real::to_rational);
        let rank = |x: &Number| x.as_real().map_or((0, 0), |r| if r.is_machine() { (1, 0) } else { (2, r.precision().bits()) });
        let want = value(&a).cmp(&value(&b)).then(rank(&a).cmp(&rank(&b)));
        prop_assert_eq!(a.cmp(&b), want);
        prop_assert_eq!(a.cmp(&b).is_eq(), a == b);
        prop_assert_eq!(a.signum(), Some(value(&a).signum()));
    }

    /// Arithmetic with a real operand is the real arithmetic.
    #[test]
    fn arithmetic_with_reals(x in any_real(), b in any_number()) {
        let a = Number::from(x.clone());
        for (got, want) in [
            (a.checked_add(&b), b.as_real().map_or_else(|| crate::real::exact_op(&x, &b.rational(), Op::Add, true), |y| x.checked_add(y))),
            (b.checked_sub(&a), b.as_real().map_or_else(|| crate::real::exact_op(&x, &b.rational(), Op::Sub, false), |y| y.checked_sub(&x))),
            (a.checked_mul(&b), b.as_real().map_or_else(|| crate::real::exact_op(&x, &b.rational(), Op::Mul, true), |y| x.checked_mul(y))),
            (b.checked_div(&a), b.as_real().map_or_else(|| crate::real::exact_op(&x, &b.rational(), Op::Div, false), |y| y.checked_div(&x))),
        ] {
            prop_assert_eq!(got, want.map(Number::from));
        }
    }

    /// Integers and reals read back from their text; fractions are
    /// expressions, not literals.
    #[test]
    fn literals_round_trip(
        x in prop_oneof![any_integer().prop_map(Number::from), any_real().prop_map(Number::from)],
    ) {
        prop_assert_eq!(x.to_string().parse::<Number>(), Ok(x));
    }

    #[test]
    fn equal_values_are_identical(r in any_rational()) {
        // A whole fraction and the integer it equals are the same Number.
        let whole = Rational::from(r.floor());
        let via_fraction = Number::from(whole.clone());
        let via_integer = Number::from(r.floor());
        let s = RandomState::new();
        prop_assert_eq!(s.hash_one(&via_fraction), s.hash_one(&via_integer));
        prop_assert_eq!(via_fraction, via_integer);
    }
}
