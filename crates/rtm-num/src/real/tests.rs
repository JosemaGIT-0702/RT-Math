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
    let ulp = pow2(mid.exponent() as i64 - i64::from(shift));
    let value = r.to_rational();
    let error = (exact - &value).abs();
    // Just below a power of two the spacing halves, so the bound does too.
    let at_power_of_two = len == 1;
    // A power of two reached from below has the even significand 2^bits in
    // the binade below (at 1 bit, 3 rounds to 4 = 0b10 * 2, not 2 = 0b1 * 2).
    let s_is_even = shift > 0 || !sig.bit(0) || (at_power_of_two && exact.abs() < value.abs());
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

fn exact_q_op(x: &Rational, y: &Rational, op: Op) -> Rational {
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
            &exact_q_op(&a.to_rational(), &b.to_rational(), op),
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
                prop_assert!(is_correctly_rounded(&r, &exact_q_op(&m(x).to_rational(), &m(y).to_rational(), op), 53));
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
                let exact = exact_q_op(&x, &y, op);
                prop_assert!(r.is_machine() || r.precision() == bits(53));
                prop_assert!(is_correctly_rounded(&r, &exact, 53), "{:?} {:?} -> {:?}", a, b, r);
            } else {
                let p = a.precision().bits().min(b.precision().bits());
                prop_assert_eq!(r.precision(), bits(p));
                let exact = exact_q_op(&a.to_rational(), &b.to_rational(), op);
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

// --- Step 5c: exact operands, powers, rounding to integers -----------------

/// `x op r` (or `r op x`) through `exact_op`, against the definition: a
/// machine real converts `r` first, a big real rounds the exact result.
fn check_exact_op(x: &Real, r: &Rational, op: Op, real_left: bool) -> Result<(), TestCaseError> {
    let got = exact_op(x, r, op, real_left);
    if x.is_machine() {
        let y = Real::from_rational(r, Precision::Machine);
        let want = if real_left {
            real_op(x, &y, op)
        } else {
            real_op(&y, x, op)
        };
        prop_assert_eq!(got, want);
        return Ok(());
    }
    let (a, b) = if real_left {
        (x.to_rational(), r.clone())
    } else {
        (r.clone(), x.to_rational())
    };
    if let Op::Div = op {
        if let Err(e) = NumError::check_division(a.is_zero(), b.is_zero()) {
            prop_assert_eq!(got, Err(e));
            return Ok(());
        }
    }
    let got = got.unwrap();
    let bits = x.precision().bits();
    prop_assert_eq!(got.precision(), x.precision());
    prop_assert!(
        is_correctly_rounded(&got, &exact_q_op(&a, &b, op), bits),
        "{:?} {:?} {:?} -> {:?}",
        x,
        op,
        r,
        got
    );
    Ok(())
}

/// The interval of values that round to the positive `r` at `bits` bits:
/// the halfway points to its neighbours (inclusive on ties).
fn rounding_interval(r: &Real, bits: u32) -> (Rational, Rational) {
    let mid = exact_mid(r);
    let len = mid.significand().clone().unsigned_abs().bit_len() as u32;
    let ulp = pow2(mid.exponent() as i64 - i64::from(bits - len));
    let v = r.to_rational();
    let quarter = Rational::new(Integer::ONE, Integer::from(4)).unwrap();
    let half = Rational::new(Integer::ONE, Integer::from(2)).unwrap();
    let below = if len == 1 {
        &ulp * &quarter
    } else {
        &ulp * &half
    };
    (&v - &below, &v + &(&ulp * &half))
}

#[test]
fn exact_operands_far_apart() {
    // The shortcuts for operands far apart, and their boundaries.
    let third = Rational::new(Integer::ONE, Integer::from(3)).unwrap();
    for e in [
        -2000i64, -400, -130, -101, -100, -99, -60, 0, 60, 99, 100, 101, 130, 400, 2000,
    ] {
        for b in [1u32, 2, 53, 100] {
            let x = Real::from_rational(&pow2(e), bits(b));
            for r in [
                third.clone(),
                -&third,
                pow2(-e),
                -pow2(e),
                Rational::from(Integer::from(7)),
            ] {
                for op in [Op::Add, Op::Sub, Op::Mul, Op::Div] {
                    for left in [true, false] {
                        check_exact_op(&x, &r, op, left).unwrap();
                        check_exact_op(&-&x, &r, op, left).unwrap();
                    }
                }
            }
        }
    }
}

#[test]
fn tiny_real_moves_a_fraction_across_a_boundary() {
    // r sits 1/(3 2^m) above the midpoint 1 + 2^-b between two b-bit
    // values; x = -2^-(m+1) moves it below. Far smaller than r, x still
    // decides the rounding, because r is that close to the boundary.
    for b in [1u32, 2, 10, 53, 100] {
        for m in (b + 3)..(b + 40) {
            let midpoint = Rational::from(Integer::ONE) + pow2(-i64::from(b));
            let r = &midpoint
                + &(pow2(-i64::from(m)) * Rational::new(Integer::ONE, Integer::from(3)).unwrap());
            let x = Real::from_rational(&-pow2(-i64::from(m) - 1), bits(b));
            for op in [Op::Add, Op::Sub] {
                for left in [true, false] {
                    check_exact_op(&x, &r, op, left).unwrap();
                    check_exact_op(&-&x, &r, op, left).unwrap();
                }
            }
        }
    }
}

#[test]
fn roots_next_to_rounding_boundaries() {
    use dashu_int::UBig;
    let half = Rational::new(Integer::ONE, Integer::from(2)).unwrap();
    let check = |x: &Integer, want: &Integer, b: u32| {
        let x_real = Real::from_rational(&Rational::from(x.clone()), bits(b));
        assert_eq!(
            x_real.to_rational(),
            Rational::from(x.clone()),
            "x has b bits"
        );
        let y = x_real.pow(&half).unwrap().unwrap();
        let want = Real::from_rational(&Rational::from(want.clone()), bits(b));
        assert_eq!(y, want, "sqrt({x}) at {b} bits");
    };
    for b in [8u32, 20, 53, 60, 100, 150, 300, 1000] {
        // B odd with b + 1 bits is the midpoint between the b-bit values
        // B - 1 and B + 1. Find B with B^2 = -c (mod 2^(b+2)) by Hensel
        // lifting; then x = B^2 + c has b bits, and sqrt(x) lies just above
        // B (by about 2^-2b relative), so it rounds up to B + 1. Several c,
        // so that B rounds to even both ways: a wrong answer then shows.
        let n = b as usize + 2;
        let modulus = UBig::ONE << n;
        for c in [7u8, 15, 23, 31] {
            let target = &modulus - UBig::from(c);
            let mut r = UBig::ONE;
            for j in 3..n {
                let m = UBig::ONE << (j + 1);
                if (&r * &r) % &m != &target % &m {
                    r += UBig::ONE << (j - 1);
                }
            }
            let half_mod = &modulus >> 1;
            let r = &r % &half_mod;
            let big_b = if r >= (&modulus >> 2) {
                r
            } else {
                &half_mod - r
            };
            let big_b = Integer::from_ibig(big_b.into());
            check(
                &(&big_b * &big_b + Integer::from(c)),
                &(&big_b + &Integer::ONE),
                b,
            );
        }
        // And just below a midpoint: (2^(b+1) - 1)^2 - 1 has b bits too.
        let top = Integer::from(2).pow(u64::from(b) + 1).unwrap() - Integer::ONE;
        check(&(&top * &top - Integer::ONE), &(&top - &Integer::ONE), b);
    }
}

#[test]
fn powers_of_reals() {
    let q = |n: i64, d: i64| Rational::new(Integer::from(n), Integer::from(d)).unwrap();
    let p = |x: f64, e: Rational| m(x).pow(&e);
    assert_eq!(p(2.0, q(1, 2)), Ok(Some(m(std::f64::consts::SQRT_2))));
    assert_eq!(p(1.5, q(3, 1)), Ok(Some(m(3.375))));
    assert_eq!(p(1.5, q(0, 1)), Ok(Some(m(1.0))));
    assert_eq!(p(4.0, q(1, 2)), Ok(Some(m(2.0))));
    assert_eq!(p(4.0, q(-3, 2)), Ok(Some(m(0.125))));
    assert_eq!(p(-2.0, q(3, 1)), Ok(Some(m(-8.0))));
    assert_eq!(p(-2.0, q(-2, 1)), Ok(Some(m(0.25))));
    assert_eq!(p(0.0, q(1, 2)), Ok(Some(m(0.0))));
    assert_eq!(p(-8.0, q(1, 3)), Ok(None)); // complex principal root
    assert_eq!(p(0.0, q(0, 1)), Err(NumError::Indeterminate));
    assert_eq!(p(0.0, q(-1, 2)), Err(NumError::DivisionByZero));
    // x^0 keeps the precision of x.
    assert_eq!(big_q(3, 2, 100).pow(&q(0, 1)), Ok(Some(big_q(1, 1, 100))));
    // Exact roots take the exact path: 2.25^(1/2) == 1.5 at 4 bits, and
    // (2^-3000)^(1/3) == 2^-1000. (A root is never a rounding tie: the q-th
    // power of a (b+1)-bit midpoint has more than b bits.)
    assert_eq!(big_q(9, 4, 4).pow(&q(1, 2)), Ok(Some(big_q(3, 2, 4))));
    let tiny = Real::from_rational(&pow2(-3000), bits(10));
    assert_eq!(
        tiny.pow(&q(1, 3)),
        Ok(Some(Real::from_rational(&pow2(-1000), bits(10))))
    );
    // Machine overflow and underflow become 53-bit big reals.
    assert_eq!(
        p(2.0, q(1024, 1)),
        Ok(Some(Real::from_rational(&pow2(1024), bits(53))))
    );
    assert_eq!(
        p(2.0, q(-1075, 1)),
        Ok(Some(Real::from_rational(&pow2(-1075), bits(53))))
    );
    // Far beyond the range of big reals.
    let huge = Rational::from(Integer::from(10).pow(30).unwrap());
    assert_eq!(big_q(3, 2, 20).pow(&huge), Err(NumError::Overflow));
    assert_eq!(big_q(1, 3, 20).pow(&huge), Err(NumError::Underflow));
    assert_eq!(big_q(3, 2, 20).pow(&-&huge), Err(NumError::Underflow));
    assert_eq!(big_q(-1, 1, 20).pow(&huge), Ok(Some(big_q(1, 1, 20))));
    // A base this close to 1 stays in range for a huge exponent:
    // (1 + 2^-200)^(2^100) = 1 + 2^-100 + (about 2^-201).
    let near_one = Real::from_rational(&(Rational::from(Integer::ONE) + pow2(-200)), bits(400));
    let y = near_one.pow(&pow2(100)).unwrap().unwrap().to_rational();
    let expected = Rational::from(Integer::ONE) + pow2(-100);
    assert!((y - expected).abs() < pow2(-199));
    // A root of degree 2^40 waits for Phase 3.
    assert_eq!(m(2.0).pow(&pow2(-40)), Ok(None));
}

#[test]
fn rounding_to_integers() {
    let i = Integer::from;
    for (x, floor, ceil, round) in [
        (m(2.5), i(2), i(3), i(2)),
        (m(3.5), i(3), i(4), i(4)),
        (m(-2.5), i(-3), i(-2), i(-2)),
        (m(-0.5), i(-1), i(0), i(0)),
        (m(-1.5), i(-2), i(-1), i(-2)),
        (m(1e-300), i(0), i(1), i(0)),
        (m(-1e-300), i(-1), i(0), i(0)),
        (m(0.0), i(0), i(0), i(0)),
        (
            m(1e20),
            Integer::from(100_000_000_000_000_000_000i128),
            Integer::from(100_000_000_000_000_000_000i128),
            Integer::from(100_000_000_000_000_000_000i128),
        ),
        (big_q(3, 2, 100), i(1), i(2), i(2)),
        (
            Real::from_rational(&pow2(-100_000), bits(10)),
            i(0),
            i(1),
            i(0),
        ),
    ] {
        assert_eq!(
            (x.floor(), x.ceil(), x.round()),
            (Ok(floor), Ok(ceil), Ok(round)),
            "{x:?}"
        );
    }
}

proptest! {
    #[test]
    fn exact_operands_are_handled_by_the_rules(x in any_real(), r in any_rational()) {
        for op in [Op::Add, Op::Sub, Op::Mul, Op::Div] {
            check_exact_op(&x, &r, op, true)?;
            check_exact_op(&x, &r, op, false)?;
        }
    }

    #[test]
    fn exact_comparison(x in any_real(), r in any_rational(), nudge in -2i64..=2) {
        // Also right next to x: x itself and x ± 2^-1000 (relative).
        let exact = x.to_rational();
        let near = &exact + &(&exact.abs() * &pow2(-1000) * Rational::from(Integer::from(nudge)));
        for r in [r, exact, near] {
            prop_assert_eq!(cmp_exact(&x, &r), x.to_rational().cmp(&r));
        }
    }

    #[test]
    fn integer_powers_are_correctly_rounded(x in any_real(), n in -25i64..25) {
        let e = Rational::from(Integer::from(n));
        let got = x.pow(&e);
        if let Err(err) = NumError::check_power(x.is_zero(), n.cmp(&0)) {
            prop_assert_eq!(got, Err(err));
            return Ok(());
        }
        let got = got.unwrap().unwrap();
        let v = x.to_rational();
        let want = if n >= 0 { v.pow(n as u64) } else { v.recip().and_then(|r| r.pow(n.unsigned_abs())) }.unwrap();
        prop_assert_eq!(&got, &Real::from_rational(&want, x.precision()));
    }

    #[test]
    fn roots_are_correctly_rounded(
        x in any_real().prop_filter_map("zero", |x| (!x.is_zero()).then(|| x.abs())),
        p in prop_oneof![-6i64..=-1, 1i64..=6],
        q in 2i64..=5,
    ) {
        let e = Rational::new(Integer::from(p), Integer::from(q)).unwrap();
        let y = x.pow(&e).unwrap().unwrap();
        prop_assert!(y.is_machine() == x.is_machine() || y.precision() == bits(53));
        // y rounds the root t, t^q == x^p: the q-th powers of the ends of
        // y's rounding interval enclose x^p.
        let (lo, hi) = rounding_interval(&y, y.precision().bits());
        let v = x.to_rational();
        let x_p = if p > 0 { v.pow(p as u64) } else { v.recip().and_then(|r| r.pow(p.unsigned_abs())) }.unwrap();
        let q = q as u64;
        prop_assert!(lo.pow(q).unwrap() <= x_p && x_p <= hi.pow(q).unwrap(), "{:?}^({}) -> {:?}", x, e, y);
        // A fraction (after reduction) of a negative base gives no real result.
        if !e.denom().is_one() {
            prop_assert_eq!((-&x).pow(&e), Ok(None));
        }
    }

    #[test]
    fn rounding_to_integers_matches_rationals(x in any_real()) {
        let v = x.to_rational();
        prop_assert_eq!(x.floor(), Ok(v.floor()));
        prop_assert_eq!(x.ceil(), Ok(v.ceil()));
        prop_assert_eq!(x.round(), Ok(v.round()));
    }
}
