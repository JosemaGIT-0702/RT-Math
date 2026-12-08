// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::hash::{BuildHasher, RandomState};

use dashu_int::ops::UnsignedAbs;
use dashu_ratio::RBig;
use proptest::prelude::*;

use super::*;
use crate::test_util::{any_integer, any_rational};

/// Lowest terms with a positive denominator.
fn is_canonical(x: &Rational) -> bool {
    x.den.is_positive() && x.num.gcd(&x.den).is_one()
}

/// The same value in `dashu-ratio`, an independent implementation.
fn reference(x: &Rational) -> RBig {
    RBig::from_parts(
        x.num.ibig().into_owned(),
        x.den.ibig().into_owned().unsigned_abs(),
    )
}

/// `n/d` from machine integers.
fn q(n: i64, d: i64) -> Rational {
    Rational::new(Integer::from(n), Integer::from(d)).unwrap()
}

fn two_63() -> Integer {
    Integer::from(2).pow(63).unwrap()
}

// --- Fixed cases -----------------------------------------------------------

#[test]
fn new_reduces_and_moves_the_sign_up() {
    let x = q(6, -4);
    assert_eq!(
        (x.numer(), x.denom()),
        (&Integer::from(-3), &Integer::from(2))
    );
    assert_eq!(q(0, -5), Rational::ZERO);
    assert_eq!(q(0, -5).denom(), &Integer::ONE);
    // Moving the sign up can leave i64 range.
    assert_eq!(q(i64::MIN, -1), Rational::from(two_63()));
    let tiny = q(1, i64::MIN);
    assert_eq!(
        (tiny.numer(), tiny.denom()),
        (&Integer::MINUS_ONE, &two_63())
    );
    // Common factors beyond i64.
    let k = Integer::from(2).pow(70).unwrap();
    let third = Rational::new(&k * Integer::from(3), &k * Integer::from(9)).unwrap();
    assert_eq!(third, q(1, 3));
}

#[test]
fn undefined_results_are_errors() {
    let i = Integer::from;
    assert_eq!(Rational::new(i(1), i(0)), Err(NumError::DivisionByZero));
    assert_eq!(Rational::new(i(0), i(0)), Err(NumError::Indeterminate));
    assert_eq!(Rational::ZERO.recip(), Err(NumError::DivisionByZero));
    assert_eq!(
        q(1, 2).checked_div(&Rational::ZERO),
        Err(NumError::DivisionByZero)
    );
    assert_eq!(
        Rational::ZERO.checked_div(&Rational::ZERO),
        Err(NumError::Indeterminate)
    );
    assert_eq!(Rational::ZERO.pow(0), Err(NumError::Indeterminate));
}

#[test]
fn rounding_matches_mathematica() {
    // Values from Mathematica: {x, Floor[x], Ceiling[x], Round[x]}.
    let table = [
        (q(5, 2), 2, 3, 2),
        (q(-5, 2), -3, -2, -2),
        (q(7, 2), 3, 4, 4),
        (q(-7, 2), -4, -3, -4),
        (q(1, 3), 0, 1, 0),
        (q(-1, 3), -1, 0, 0),
        (q(-2, 3), -1, 0, -1),
    ];
    for (x, floor, ceil, round) in table {
        assert_eq!(x.floor(), Integer::from(floor), "Floor[{x}]");
        assert_eq!(x.ceil(), Integer::from(ceil), "Ceiling[{x}]");
        assert_eq!(x.round(), Integer::from(round), "Round[{x}]");
    }
}

#[test]
fn arithmetic_examples() {
    assert_eq!(q(1, 2) + q(1, 3), q(5, 6));
    assert_eq!(q(1, 6) + q(1, 3), q(1, 2)); // shared factor in the denominators
    assert_eq!(q(1, 6) - q(1, 6), Rational::ZERO);
    assert_eq!(q(2, 3) * q(9, 4), q(3, 2));
    assert_eq!(q(2, 3).pow(2), Ok(q(4, 9)));
    assert_eq!(q(2, 3).recip().unwrap().pow(2), Ok(q(9, 4))); // (2/3)^-2
    assert_eq!(q(-1, 2).pow(3), Ok(q(-1, 8)));
    assert_eq!(q(-3, 4).recip(), Ok(q(-4, 3)));

    let half_sum = q(1, 2) + q(1, 2);
    assert!(half_sum.is_integer());
    assert_eq!(half_sum.as_integer(), Some(&Integer::ONE));
    assert_eq!(q(1, 2).as_integer(), None);

    let max = Rational::from(i64::MAX);
    assert_eq!(max + Rational::ONE, Rational::from(two_63()));
}

#[test]
fn printing() {
    assert_eq!(q(-1, 3).to_string(), "-1/3");
    assert_eq!(q(10, 2).to_string(), "5");
    assert_eq!(format!("[{:>4}]", q(1, 2)), "[ 1/2]");
    assert_eq!(format!("{:?}", q(10, 2)), "Rational(5/1)");
}

// --- Random tests against dashu-ratio -----------------------------------------

proptest! {
    #[test]
    fn construction_matches_reference(n in any_integer(), d in any_integer()) {
        prop_assume!(!d.is_zero());
        let x = Rational::new(n.clone(), d.clone()).unwrap();
        prop_assert!(is_canonical(&x));
        let want = RBig::from_parts(n.ibig().into_owned(), d.ibig().into_owned().unsigned_abs());
        let want = if d.is_negative() { -want } else { want };
        prop_assert_eq!(reference(&x), want);
    }

    #[test]
    fn arithmetic_matches_reference(a in any_rational(), b in any_rational()) {
        let (ra, rb) = (reference(&a), reference(&b));
        for (got, want) in [
            (&a + &b, &ra + &rb),
            (&a - &b, &ra - &rb),
            (&a * &b, &ra * &rb),
            (-&a, -&ra),
        ] {
            prop_assert!(is_canonical(&got));
            prop_assert_eq!(reference(&got), want);
        }
        if !b.is_zero() {
            let quotient = a.checked_div(&b).unwrap();
            prop_assert!(is_canonical(&quotient));
            prop_assert_eq!(reference(&quotient), &ra / &rb);
        }
    }

    #[test]
    fn assigning_operators_agree(a in any_rational(), b in any_rational()) {
        let mut x = a.clone();
        x += &b;
        x *= &b;
        x -= &a;
        prop_assert_eq!(x, (&a + &b) * &b - &a);
    }

    #[test]
    fn pow_and_recip(a in any_rational(), e in 0u32..12) {
        prop_assume!(!(a.is_zero() && e == 0));
        let p = a.pow(e).unwrap();
        prop_assert!(is_canonical(&p));
        prop_assert_eq!(reference(&p), reference(&a).pow(e as isize));
        if !a.is_zero() {
            let r = a.recip().unwrap();
            prop_assert!(is_canonical(&r));
            prop_assert_eq!(&a * &r, Rational::ONE);
            prop_assert_eq!(r.recip().unwrap(), a);
        }
    }

    #[test]
    fn order_matches_reference(a in any_rational(), b in any_rational()) {
        prop_assert_eq!(a.cmp(&b), reference(&a).cmp(&reference(&b)));
        prop_assert_eq!(a.signum(), a.cmp(&Rational::ZERO) as i32);
    }

    #[test]
    fn rounding_laws(a in any_rational()) {
        let (f, c, r) = (Rational::from(a.floor()), Rational::from(a.ceil()), a.round());
        prop_assert!(f <= a && a < &f + &Rational::ONE);
        prop_assert!(&c - &Rational::ONE < a && a <= c);
        let distance = (&a - &Rational::from(r.clone())).abs();
        let half = q(1, 2);
        prop_assert!(distance <= half);
        if distance == half {
            prop_assert!(r.is_even(), "tie {} rounded to odd {}", a, r);
        }
    }

    #[test]
    fn equal_values_are_identical(a in any_rational(), k in any_integer()) {
        // a = n/d also arrives as (n*k)/(d*k), and must end up identical.
        prop_assume!(!k.is_zero());
        let scaled = Rational::new(a.numer() * &k, a.denom() * &k).unwrap();
        let s = RandomState::new();
        prop_assert_eq!(s.hash_one(&scaled), s.hash_one(&a));
        prop_assert_eq!(scaled, a);
    }
}
