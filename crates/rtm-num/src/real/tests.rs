// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::hash::{BuildHasher, RandomState};

use dashu_int::ops::{BitTest, UnsignedAbs};
use proptest::prelude::*;

use super::*;
use crate::test_util::{any_normal_f64, any_rational, any_real, bits};

fn m(x: f64) -> Real {
    Real::from_f64(x).unwrap()
}

/// `n/d` correctly rounded to `b` bits.
fn big_q(n: i64, d: i64, b: u32) -> Real {
    let r = Rational::new(Integer::from(n), Integer::from(d)).unwrap();
    Real::from_rational(&r, bits(b))
}

fn pow2(e: i64) -> Rational {
    let p = Integer::from(2).pow(e.unsigned_abs()).unwrap();
    if e >= 0 {
        Rational::from(p)
    } else {
        Rational::new(Integer::ONE, p).unwrap()
    }
}

/// Is `r` the value `exact` correctly rounded (to nearest, ties to even) to
/// `bits` significant bits? Checked with exact rational arithmetic only,
/// independently of the backend's rounding code.
fn is_correctly_rounded(r: &Real, exact: &Rational, bits: u32) -> bool {
    let mid = exact_mid(r);
    let sig = mid.significand().clone().unsigned_abs();
    if sig == dashu_int::UBig::ZERO {
        return exact.is_zero();
    }
    // Write |r| = s * 2^e with s having exactly `bits` bits; 2^e is one ulp.
    let len = sig.bit_len() as u32;
    assert!(len <= bits, "{r:?} has more than {bits} bits");
    let shift = bits - len;
    let s_is_even = shift > 0 || !sig.bit(0);
    let ulp = pow2(mid.exponent() as i64 - i64::from(shift));
    let value = r.to_rational();
    let error = (exact - &value).abs();
    // Just below a power of two the spacing halves, so the bound does too.
    let at_power_of_two = len == 1;
    let bound = if at_power_of_two && exact.abs() < value.abs() {
        ulp * Rational::new(Integer::ONE, Integer::from(4)).unwrap()
    } else {
        ulp * Rational::new(Integer::ONE, Integer::from(2)).unwrap()
    };
    match error.cmp(&bound) {
        Ordering::Less => true,
        Ordering::Equal => s_is_even,
        Ordering::Greater => false,
    }
}

fn exact_op(x: &Rational, y: &Rational, op: Op) -> Rational {
    match op {
        Op::Add => x + y,
        Op::Sub => x - y,
        Op::Mul => x * y,
        Op::Div => x.checked_div(y).unwrap(),
    }
}

fn real_op(a: &Real, b: &Real, op: Op) -> Result<Real, NumError> {
    match op {
        Op::Add => a.checked_add(b),
        Op::Sub => a.checked_sub(b),
        Op::Mul => a.checked_mul(b),
        Op::Div => a.checked_div(b),
    }
}

const OPS: [Op; 4] = [Op::Add, Op::Sub, Op::Mul, Op::Div];

// --- Fixed cases -----------------------------------------------------------

#[test]
fn precision_in_digits() {
    assert_eq!(Precision::from_digits(30.0), Some(bits(100)));
    assert!((Precision::Machine.digits() - 15.954589770191003).abs() < 1e-12);
    // Whole digit counts survive the trip through bits.
    for n in 1..=100_000u32 {
        let p = Precision::from_digits(f64::from(n)).unwrap();
        assert_eq!(p.digits().floor(), f64::from(n), "{n} digits");
    }
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, 2e9] {
        assert_eq!(Precision::from_digits(bad), None, "{bad}");
    }
}

#[test]
fn machine_reals_are_finite_and_have_no_negative_zero() {
    assert_eq!(Real::from_f64(f64::NAN), None);
    assert_eq!(Real::from_f64(f64::INFINITY), None);
    let (zero, minus_zero) = (m(0.0), m(-0.0));
    let s = RandomState::new();
    assert_eq!(zero, minus_zero);
    assert_eq!(s.hash_one(&zero), s.hash_one(&minus_zero));
    assert_eq!(-&zero, zero);
    assert_eq!(m(0.0).checked_mul(&m(-1.0)), Ok(zero));
}

#[test]
fn subnormals_become_big_reals() {
    let tiny = m(5e-324); // the smallest subnormal, 2^-1074
    assert_eq!(tiny.precision(), bits(53));
    assert_eq!(tiny.to_rational(), pow2(-1074));
    assert_eq!(tiny.to_f64(), None);
}

#[test]
fn overflow_and_underflow_become_big_reals() {
    let cases = [
        (m(1e308), m(10.0), Op::Mul),
        (m(1e308), m(1e308), Op::Add),
        (m(1e-200), m(1e-200), Op::Mul),
        (m(f64::MIN_POSITIVE), m(2.0), Op::Div),
        (m(f64::MIN_POSITIVE * 1.5), m(f64::MIN_POSITIVE), Op::Sub),
    ];
    for (a, b, op) in cases {
        let r = real_op(&a, &b, op).unwrap();
        assert_eq!(r.precision(), bits(53), "{a:?} {b:?}");
        assert!(is_correctly_rounded(
            &r,
            &exact_op(&a.to_rational(), &b.to_rational(), op),
            53
        ));
    }
    assert_eq!(
        m(f64::MIN_POSITIVE)
            .checked_div(&m(2.0))
            .unwrap()
            .to_rational(),
        pow2(-1023)
    );
    // Back in range, the result is a machine real again.
    let huge = m(1e308).checked_mul(&m(10.0)).unwrap();
    assert!(huge.checked_div(&m(10.0)).unwrap().is_machine());
}

#[test]
fn big_reals_have_a_finite_exponent_range() {
    // Repeated squaring keeps the significand small but doubles the exponent.
    let mut x = big_q(10, 1, 53).to_precision(bits(53));
    let mut y = big_q(1, 10, 53);
    let (mut overflow, mut underflow) = (None, None);
    for _ in 0..70 {
        match x.checked_mul(&x) {
            Ok(next) => x = next,
            Err(e) => overflow = overflow.or(Some(e)),
        }
        match y.checked_mul(&y) {
            Ok(next) => y = next,
            Err(e) => underflow = underflow.or(Some(e)),
        }
    }
    assert_eq!(overflow, Some(NumError::Overflow));
    assert_eq!(underflow, Some(NumError::Underflow));
}

#[test]
fn sums_are_correctly_rounded_despite_the_backend() {
    // dashu-float 0.6.3's own subtraction gives 11*2^-2 = 2.75 here, which
    // needs 4 bits. 3 - 7/32 = 2.78125 rounds to 3 at 3 bits.
    let r = big_q(3, 1, 3).checked_sub(&big_q(7, 32, 3)).unwrap();
    assert_eq!(r, big_q(3, 1, 3));
    // A far smaller operand affects the result only through its sign.
    let one = big_q(1, 1, 10);
    let far = Real::from_rational(&pow2(-100_000), bits(10));
    assert_eq!(one.checked_add(&far).unwrap(), one);
    assert_eq!(one.checked_sub(&far).unwrap(), one);
    let below = big_q(1, 1, 10)
        .checked_sub(&Real::from_rational(&pow2(-12), bits(10)))
        .unwrap();
    assert_eq!(below, one); // 1 - 2^-12 rounds back up to 1 at 10 bits

    // On an exact midpoint only the far operand's sign decides. 1 + 2^-10
    // (20 bits) lies halfway between 1 and 1 + 2^-9 at 10 bits.
    let midpoint = Real::from_rational(&(Rational::ONE + pow2(-10)), bits(20));
    let up = Real::from_rational(&(Rational::ONE + pow2(-9)), bits(10));
    assert_eq!(midpoint.checked_add(&far).unwrap(), up);
    assert_eq!(midpoint.checked_sub(&far).unwrap(), one);
    assert_eq!(midpoint.checked_add(&big_q(0, 1, 10)).unwrap(), one); // tie: to even
}

#[test]
fn undefined_results_are_errors() {
    for (zero, one) in [(m(0.0), m(1.0)), (big_q(0, 1, 60), big_q(1, 1, 60))] {
        assert_eq!(one.checked_div(&zero), Err(NumError::DivisionByZero));
        assert_eq!(zero.checked_div(&zero), Err(NumError::Indeterminate));
    }
}

#[test]
fn precision_rules() {
    let (a, b) = (big_q(1, 3, 100), big_q(1, 7, 60));
    assert_eq!(a.checked_add(&b).unwrap().precision(), bits(60));
    assert!(a.checked_mul(&m(2.0)).unwrap().is_machine());
    assert!(m(2.0).checked_sub(&a).unwrap().is_machine());
}

#[test]
fn order_breaks_ties_by_kind_then_precision() {
    let one = [m(1.0), big_q(1, 1, 10), big_q(1, 1, 60)];
    assert!(one[0] < one[1] && one[1] < one[2]);
    assert_ne!(one[1], one[2]);
    // The machine real 0.1 is slightly above 1/10.
    assert!(m(0.1) > big_q(1, 10, 200));
}

#[test]
fn conversions() {
    let third = big_q(1, 3, 100);
    assert_eq!(
        third.to_precision(Precision::Machine),
        Real::from_rational(
            &Rational::new(Integer::ONE, Integer::from(3)).unwrap(),
            Precision::Machine
        )
    );
    assert_eq!(
        third.to_precision(Precision::Machine).to_f64(),
        Some(1.0 / 3.0)
    );
    let far = big_q(1, 1, 60)
        .checked_mul(&m(1e300))
        .unwrap()
        .checked_mul(&m(1e300))
        .unwrap();
    assert_eq!(far.to_f64(), None);
    assert_eq!(far.to_precision(Precision::Machine).precision(), bits(53));
    assert_eq!(
        m(0.1)
            .to_precision(bits(80))
            .to_precision(Precision::Machine),
        m(0.1)
    );
}

// --- Random tests: correct rounding checked with exact fractions ------------------

proptest! {
    #[test]
    fn machine_arithmetic_is_ieee_until_out_of_range(x in any_normal_f64(), y in any_normal_f64()) {
        for (op, ieee) in [(Op::Add, x + y), (Op::Sub, x - y), (Op::Mul, x * y), (Op::Div, x / y)] {
            let r = real_op(&m(x), &m(y), op).unwrap();
            if ieee.is_normal() || (ieee == 0.0 && matches!(op, Op::Add | Op::Sub)) {
                prop_assert_eq!(r.clone(), m(ieee));
            } else {
                prop_assert_eq!(r.precision(), bits(53));
                prop_assert!(is_correctly_rounded(&r, &exact_op(&m(x).to_rational(), &m(y).to_rational(), op), 53));
            }
        }
    }

    #[test]
    fn arithmetic_is_correctly_rounded(a in any_real(), b in any_real()) {
        for op in OPS {
            if matches!(op, Op::Div) && b.is_zero() {
                continue;
            }
            let r = real_op(&a, &b, op).unwrap();
            if a.is_machine() || b.is_machine() {
                // Machine arithmetic first rounds both operands to f64 when
                // they fit, then rounds the result to 53 bits.
                let (x, y) = match (a.to_f64(), b.to_f64()) {
                    (Some(x), Some(y)) => (m(x).to_rational(), m(y).to_rational()),
                    _ => (a.to_rational(), b.to_rational()),
                };
                let exact = exact_op(&x, &y, op);
                prop_assert!(r.is_machine() || r.precision() == bits(53));
                prop_assert!(is_correctly_rounded(&r, &exact, 53), "{:?} {:?} -> {:?}", a, b, r);
            } else {
                let p = a.precision().bits().min(b.precision().bits());
                prop_assert_eq!(r.precision(), bits(p));
                let exact = exact_op(&a.to_rational(), &b.to_rational(), op);
                prop_assert!(is_correctly_rounded(&r, &exact, p), "{:?} {:?} -> {:?}", a, b, r);
            }
        }
    }

    #[test]
    fn conversion_from_rationals_is_correctly_rounded(r in any_rational(), b in 2u32..300) {
        let big = Real::from_rational(&r, bits(b));
        prop_assert_eq!(big.precision(), bits(b));
        prop_assert!(is_correctly_rounded(&big, &r, b));
        let machine = Real::from_rational(&r, Precision::Machine);
        prop_assert!(machine.is_machine() || machine.precision() == bits(53));
        prop_assert!(is_correctly_rounded(&machine, &r, 53));
    }

    #[test]
    fn changing_precision_rounds_correctly(a in any_real(), b in 2u32..300) {
        let exact = a.to_rational();
        let r = a.to_precision(bits(b));
        prop_assert!(is_correctly_rounded(&r, &exact, b));
        if b >= a.precision().bits() {
            prop_assert_eq!(r.to_rational(), exact); // raising keeps the value
        }
    }

    #[test]
    fn order_follows_exact_values(a in any_real(), b in any_real()) {
        let by_value = a.to_rational().cmp(&b.to_rational());
        if by_value != Ordering::Equal {
            prop_assert_eq!(a.cmp(&b), by_value);
        }
        prop_assert_eq!(a == b, a.cmp(&b) == Ordering::Equal);
        if a == b {
            let s = RandomState::new();
            prop_assert_eq!(s.hash_one(&a), s.hash_one(&b));
        }
        prop_assert_eq!(a.signum(), a.to_rational().signum());
    }

    #[test]
    fn negation_and_absolute_value(a in any_real()) {
        prop_assert_eq!(-(-&a), a.clone());
        prop_assert_eq!((-&a).to_rational(), -a.to_rational());
        prop_assert_eq!((-&a).precision(), a.precision());
        prop_assert!(!a.abs().is_negative());
    }
}
