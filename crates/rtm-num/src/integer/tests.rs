// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::hash::{BuildHasher, RandomState};

use proptest::prelude::*;

use super::*;
use crate::test_util::any_integer;

/// The one-representation rule: big only when outside i64 range.
fn is_canonical(x: &Integer) -> bool {
    match &x.0 {
        Repr::Small(_) => true,
        Repr::Big(b) => i64::try_from(&**b).is_err(),
    }
}

fn reference(x: &Integer) -> IBig {
    x.ibig().into_owned()
}

fn int(s: &str) -> Integer {
    s.parse().unwrap()
}

/// 2^63, the first positive value that does not fit in i64.
fn two_63() -> Integer {
    int("9223372036854775808")
}

// --- Fixed cases -----------------------------------------------------------

#[test]
fn promotes_on_overflow_and_demotes_back() {
    let max = Integer::from(i64::MAX);
    let over = &max + &Integer::ONE;
    assert!(over.to_i64().is_none());
    assert_eq!(over, two_63());
    let back = &over - &Integer::ONE;
    assert_eq!(back.to_i64(), Some(i64::MAX));

    let min = Integer::from(i64::MIN);
    assert_eq!(
        (&min * &min).to_string(),
        "85070591730234615865843651857942052864"
    );
    assert_eq!(-&min, two_63());
    assert_eq!((-two_63()).to_i64(), Some(i64::MIN));
    assert_eq!(min.abs(), two_63());
}

#[test]
fn floor_division_matches_quotient_and_mod() {
    // Values from Mathematica: {a, b, Quotient[a, b], Mod[a, b]}.
    let table = [
        (7, 2, 3, 1),
        (7, -2, -4, -1),
        (-7, 2, -4, 1),
        (-7, -2, 3, -1),
    ];
    let k = Integer::from(2).pow(70).unwrap();
    for (a, b, q, r) in table {
        let (a, b) = (Integer::from(a), Integer::from(b));
        let expected = (Integer::from(q), Integer::from(r));
        assert_eq!(a.div_rem_floor(&b).unwrap(), expected, "{a} / {b}");
        // Same table on the big path: (a*k) / (b*k) = q, remainder r*k.
        let big = (&a * &k).div_rem_floor(&(&b * &k)).unwrap();
        assert_eq!(big, (expected.0, expected.1 * &k), "{a}k / {b}k");
    }
    let min = Integer::from(i64::MIN);
    assert_eq!(
        min.div_rem_floor(&Integer::MINUS_ONE).unwrap(),
        (two_63(), Integer::ZERO)
    );
}

#[test]
fn division_by_zero() {
    let zero = Integer::ZERO;
    let one = Integer::ONE;
    let big = two_63();
    assert_eq!(one.div_floor(&zero), Err(NumError::DivisionByZero));
    assert_eq!(big.rem_floor(&zero), Err(NumError::DivisionByZero));
    assert_eq!(zero.div_rem_floor(&zero), Err(NumError::Indeterminate));
}

#[test]
fn gcd_and_lcm_match_mathematica() {
    let i = Integer::from;
    assert_eq!(i(-12).gcd(&i(18)), i(6));
    assert_eq!(i(0).gcd(&i(0)), i(0));
    assert_eq!(i(0).gcd(&i(-5)), i(5));
    assert_eq!(i(-4).lcm(&i(6)), i(12));
    assert_eq!(i(0).lcm(&i(5)), i(0));
    // The gcd of two i64 values can itself be 2^63.
    assert_eq!(i(i64::MIN).gcd(&i(i64::MIN)), two_63());
    assert_eq!(i(i64::MIN).gcd(&i(0)), two_63());
}

#[test]
fn powers() {
    let i = Integer::from;
    assert_eq!(i(0).pow(0), Err(NumError::Indeterminate));
    assert_eq!(i(5).pow(0), Ok(i(1)));
    assert_eq!(i(0).pow(5), Ok(i(0)));
    assert_eq!(i(-1).pow(u64::MAX), Ok(i(-1)));
    assert_eq!(i(-2).pow(63), Ok(i(i64::MIN)));
    assert_eq!(i(2).pow(63), Ok(two_63()));
    assert_eq!(i(2).pow(64).unwrap().to_string(), "18446744073709551616");
}

#[test]
fn parsing() {
    let p = Integer::from_str_radix;
    assert_eq!(p("ff", 16), Ok(Integer::from(255)));
    assert_eq!(p("FF", 16), Ok(Integer::from(255)));
    assert_eq!(p("+ff", 16), Ok(Integer::from(255)));
    assert_eq!(p("-ff", 16), Ok(Integer::from(-255)));
    assert_eq!(p("-9223372036854775808", 10), Ok(Integer::from(i64::MIN)));
    assert_eq!(p("9223372036854775808", 10), Ok(two_63()));
    assert_eq!(
        int("-123456789012345678901234567890").to_string(),
        "-123456789012345678901234567890"
    );

    assert_eq!(p("", 10), Err(ParseNumberError::Empty));
    assert_eq!(p("-", 10), Err(ParseNumberError::Empty));
    assert_eq!(p("1_0", 10), Err(ParseNumberError::InvalidDigit));
    assert_eq!(p(" 1", 10), Err(ParseNumberError::InvalidDigit));
    assert_eq!(p("+-5", 10), Err(ParseNumberError::InvalidDigit));
    assert_eq!(p("z", 16), Err(ParseNumberError::InvalidDigit));
    assert_eq!(p("1", 1), Err(ParseNumberError::InvalidRadix(1)));
    assert_eq!(p("1", 37), Err(ParseNumberError::InvalidRadix(37)));
}

#[test]
fn printing() {
    assert_eq!(Integer::from(-255).to_string_radix(16), "-ff");
    assert_eq!(Integer::from(255).to_string_radix(36), "73");
    assert_eq!(format!("[{:>5}]", Integer::from(42)), "[   42]");
    assert_eq!(format!("{:?}", Integer::from(-3)), "Integer(-3)");
}

#[test]
#[should_panic(expected = "base 37 is not between 2 and 36")]
fn printing_in_an_invalid_base_panics() {
    Integer::from(1).to_string_radix(37);
}

// --- Random tests against the backend ----------------------------------------

proptest! {
    #[test]
    fn add_sub_mul_neg_match_backend(a in any_integer(), b in any_integer()) {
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
    }

    #[test]
    fn assigning_operators_agree(a in any_integer(), b in any_integer()) {
        let mut x = a.clone();
        x += &b;
        x *= &b;
        x -= &a;
        prop_assert_eq!(x, (&a + &b) * &b - &a);
    }

    #[test]
    fn floor_division_laws(a in any_integer(), b in any_integer()) {
        prop_assume!(!b.is_zero());
        let (q, r) = a.div_rem_floor(&b).unwrap();
        prop_assert!(is_canonical(&q) && is_canonical(&r));
        prop_assert_eq!(&(&q * &b) + &r, a.clone());
        prop_assert!(r.abs() < b.abs());
        prop_assert!(r.is_zero() || r.is_negative() == b.is_negative());
        prop_assert_eq!((&a * &b).div_exact(&b), a);
    }

    #[test]
    fn gcd_and_lcm_laws(a in any_integer(), b in any_integer()) {
        let g = a.gcd(&b);
        prop_assert!(is_canonical(&g) && !g.is_negative());
        // The backend panics on gcd(0, 0), which is 0 here (GCD[0, 0] = 0).
        let want = if a.is_zero() && b.is_zero() {
            IBig::ZERO
        } else {
            IBig::from((&reference(&a)).gcd(&reference(&b)))
        };
        prop_assert_eq!(reference(&g), want);
        if !g.is_zero() {
            prop_assert!(a.rem_floor(&g).unwrap().is_zero());
            prop_assert!(b.rem_floor(&g).unwrap().is_zero());
        }
        let l = a.lcm(&b);
        prop_assert!(is_canonical(&l) && !l.is_negative());
        prop_assert_eq!(&l * &g, (&a * &b).abs());
    }

    #[test]
    fn pow_matches_backend(a in any_integer(), e in 0u64..40) {
        prop_assume!(!(a.is_zero() && e == 0));
        let p = a.pow(e).unwrap();
        prop_assert!(is_canonical(&p));
        prop_assert_eq!(reference(&p), reference(&a).pow(e as usize));
    }

    #[test]
    fn order_and_sign_match_backend(a in any_integer(), b in any_integer()) {
        prop_assert_eq!(a.cmp(&b), reference(&a).cmp(&reference(&b)));
        prop_assert_eq!(a.signum(), a.cmp(&Integer::ZERO) as i32);
        prop_assert_eq!(a.is_even(), reference(&a) % IBig::from(2u8) == IBig::ZERO);
    }

    #[test]
    fn equal_values_are_identical(a in any_integer()) {
        // However a value is built, it ends up in the same form, so `==` and
        // `Hash` agree with numeric equality.
        let rebuilt = Integer::from_ibig(reference(&a));
        let s = RandomState::new();
        prop_assert_eq!(s.hash_one(&rebuilt), s.hash_one(&a));
        prop_assert_eq!(rebuilt, a);
    }

    #[test]
    fn text_round_trips(a in any_integer(), radix in 2u32..=36) {
        prop_assert_eq!(a.to_string(), reference(&a).to_string());
        prop_assert_eq!(a.to_string().parse::<Integer>(), Ok(a.clone()));
        prop_assert_eq!(Integer::from_str_radix(&a.to_string_radix(radix), radix), Ok(a.clone()));
        prop_assert_eq!(
            Integer::from_str_radix(&a.to_string_radix(radix).to_uppercase(), radix),
            Ok(a)
        );
    }
}

#[test]
fn bit_len() {
    for (n, bits) in [("0", 0), ("1", 1), ("-1", 1), ("1000", 10), ("-1024", 11)] {
        assert_eq!(n.parse::<Integer>().unwrap().bit_len(), bits, "{n}");
    }
    let big: Integer = "-18446744073709551616".parse().unwrap(); // -2^64
    assert_eq!(big.bit_len(), 65);
    assert_eq!(Integer::from(i64::MIN).bit_len(), 64);
}

#[test]
fn partial_factors() {
    let int = |s: &str| s.parse::<Integer>().unwrap();
    let show = |n: &Integer| {
        n.partial_factors()
            .iter()
            .map(|(m, k)| format!("{m}^{k}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    for (n, factors) in [
        ("0", ""),
        ("1", ""),
        ("-1", ""),
        ("12", "2^2 3^1"),
        ("-12", "2^2 3^1"),
        ("65521", "65521^1"),
        ("65537", "65537^1"),
        // 3 (2^61 - 1)^2.
        (
            "15950735949418990461010626668081971203",
            "3^1 2305843009213693951^2",
        ),
        // 65537^2 65539^2 3: a composite perfect power.
        ("55346987904042270747", "3^1 4295229443^2"),
        // 65521^2 (2^61 - 1): 65521 is below 2^16.
        (
            "9898987361274164408575983391",
            "65521^2 2305843009213693951^1",
        ),
        // 65537^2 (2^61 - 1) stays.
        (
            "9903822548043788861405265919",
            "9903822548043788861405265919^1",
        ),
        // 2^64 3^5 7.
        ("31377911669379947298816", "2^64 3^5 7^1"),
    ] {
        assert_eq!(show(&int(n)), factors, "{n}");
    }
}

/// [`Integer::partial_factors`] the plain way: each prime below 2^16 by a
/// remainder of the whole number.
fn partial_factors_plainly(n: &Integer) -> Vec<(Integer, u64)> {
    let mut factors = Vec::new();
    let mut rest = n.abs();
    if rest.is_zero() || rest.is_one() {
        return factors;
    }
    for p in (2u32..1 << 16).filter(|&p| (2..p).take_while(|d| d * d <= p).all(|d| p % d != 0)) {
        let p = Integer::from(u64::from(p));
        let mut k = 0;
        while rest.rem_floor(&p).unwrap().is_zero() {
            rest = rest.div_exact(&p);
            k += 1;
        }
        if k > 0 {
            factors.push((p, k));
        }
    }
    if !rest.is_one() {
        factors.push(rest.perfect_power());
    }
    factors.sort();
    factors
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Big numbers with small prime factors (the runs of primes, and what is
    /// left falling into `i64` range on the way) factor as the plain way.
    #[test]
    fn partial_factors_of_big_numbers(
        small in prop::collection::vec((0usize..6542, 1u32..5), 0..8),
        cofactor in any::<u64>(),
        square in any::<bool>(),
    ) {
        let primes = super::factors::small_primes();
        let mut n = Integer::from(cofactor | 1);
        if square {
            n = &n * &n;
        }
        for &(i, k) in &small {
            for _ in 0..k {
                n = &n * &Integer::from(u64::from(primes[i]));
            }
        }
        prop_assert_eq!(n.partial_factors(), partial_factors_plainly(&n), "{}", n);
    }
}

#[test]
fn perfect_powers() {
    let int = |s: &str| s.parse::<Integer>().unwrap();
    for (n, m, k) in [
        ("0", "0", 1),
        ("1", "1", 1),
        ("2", "2", 1),
        ("8", "2", 3),
        ("36", "6", 2),
        ("64", "2", 6),
        ("12", "12", 1),
        ("1000000", "10", 6),
        ("18446744073709551616", "2", 64),
        // 3^40
        ("12157665459056928801", "3", 40),
        // 65537^3
        ("281487861809153", "65537", 3),
    ] {
        assert_eq!(int(n).perfect_power(), (int(m), k), "{n}");
    }
}
