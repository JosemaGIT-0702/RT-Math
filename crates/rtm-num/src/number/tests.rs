// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::hash::{BuildHasher, RandomState};

use proptest::prelude::*;

use super::*;
use crate::test_util::{any_number, any_rational};

/// RFC 0001: never a fraction with denominator 1.
fn is_canonical(x: &Number) -> bool {
    match &x.0 {
        Repr::Integer(_) => true,
        Repr::Rational(r) => !r.is_integer(),
    }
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
    let one = q(1, 2) + q(1, 2);
    assert_eq!(one.as_integer(), Some(&Integer::ONE));
    assert_eq!(one.as_rational(), None);
    assert_eq!(int(2) * q(1, 2), Number::ONE);
    assert_eq!(q(1, 3) - q(1, 3), Number::ZERO);
    assert_eq!(q(4, 2), int(2));
    assert_eq!(int(6).checked_div(&int(3)), Ok(int(2)));
    assert_eq!(int(1).checked_div(&q(1, 2)), Ok(int(2)));
    assert_eq!(int(1) + q(1, 2), q(3, 2));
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
        (int(-4), q(1, 2), None), // 2 I
        (int(-8), q(2, 3), None), // 4 (-1)^(2/3)
        (int(-1), q(1, 2), None), // I
        (int(0), q(1, 2), Some(int(0))),
        (int(1), q(1, 3), Some(int(1))),
        (q(1, 2), int(0), Some(int(1))), // found by the random tests: once gave 1/1
        (q(1, 2), int(-2), Some(int(4))),
        (q(-1, 2), int(-3), Some(int(-8))),
        (int(-1), ten_to(30), Some(int(1))),
        (int(-1), ten_to(30) + int(1), Some(int(-1))),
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

// --- Random tests against Rational arithmetic --------------------------------

proptest! {
    #[test]
    fn arithmetic_matches_rational(a in any_number(), b in any_number()) {
        let (ra, rb) = (a.rational().into_owned(), b.rational().into_owned());
        for (got, want) in [
            (&a + &b, &ra + &rb),
            (&a - &b, &ra - &rb),
            (&a * &b, &ra * &rb),
            (-&a, -&ra),
            (a.abs(), ra.abs()),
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
    fn assigning_operators_agree(a in any_number(), b in any_number()) {
        let mut x = a.clone();
        x += &b;
        x *= &b;
        x -= &a;
        prop_assert_eq!(x, (&a + &b) * &b - &a);
    }

    #[test]
    fn integer_powers_match_rational(a in any_number(), e in -12i64..12) {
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
        // Fractional powers of negative numbers are complex.
        prop_assert_eq!((-Number::from(r_to_q)).pow(&exp), Ok(None));
    }

    #[test]
    fn order_matches_rational(a in any_number(), b in any_number()) {
        prop_assert_eq!(a.cmp(&b), a.rational().cmp(&b.rational()));
        prop_assert_eq!(a.signum(), a.cmp(&Number::ZERO) as i32);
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
