// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::*;
use crate::test_util::{any_integer, any_rational};

const P63: u64 = (1 << 63) - 25; // the largest prime below 2^63
const P62: u64 = (1 << 62) - 57;
const P61: u64 = (1 << 61) - 1;

fn field(p: u64) -> PrimeField {
    PrimeField::new(p).unwrap()
}

fn int(n: i128) -> Integer {
    Integer::from(n)
}

/// Primes of every size that matters: 2 (where p - 1 = 1), tiny ones (where
/// most random values are 0 or 1), word-sized ones near the 2^63 limit, and
/// random ones.
fn any_field() -> impl Strategy<Value = PrimeField> {
    prop_oneof![
        prop::sample::select(vec![2u64, 3, 5, 7, 1_000_003, (1 << 31) - 1, P61, P62, P63]),
        (2u64..1 << 63).prop_map(|n| (n..).find(|&m| is_prime(m)).unwrap()),
    ]
    .prop_map(field)
}

#[test]
fn primality_matches_a_sieve() {
    const N: usize = 200_000;
    let mut sieve = vec![true; N];
    sieve[0] = false;
    sieve[1] = false;
    for i in 2..N {
        if sieve[i] {
            for j in (i * i..N).step_by(i) {
                sieve[j] = false;
            }
        }
    }
    for (n, &prime) in sieve.iter().enumerate() {
        assert_eq!(is_prime(n as u64), prime, "{n}");
    }
}

#[test]
fn primality_of_hard_cases() {
    // Checked with PrimeQ.
    let primes = [P63, P62, P61, (1 << 31) - 1, 2_147_483_629, u64::MAX - 58];
    for p in primes {
        assert!(is_prime(p), "{p}");
    }
    let composites = [
        // Carmichael numbers.
        561,
        41_041,
        825_265,
        // Strong pseudoprimes to the bases 2, 3, 5, 7 and to 2 ... 23: the
        // tests with fewer bases call them prime.
        3_215_031_751,
        3_825_123_056_546_413_051,
        // A product of two primes near 2^31, and a square.
        2_147_483_647 * 2_147_483_629,
        2_147_483_647 * 2_147_483_647,
        u64::MAX,
    ];
    for n in composites {
        assert!(!is_prime(n), "{n}");
    }
}

#[test]
fn moduli_must_be_primes_below_2_pow_63() {
    for p in [0, 1, 4, 6, 561, 3_825_123_056_546_413_051] {
        assert_eq!(PrimeField::new(p), Err(ModulusError::NotPrime), "{p}");
    }
    for p in [1 << 63, u64::MAX - 58, u64::MAX] {
        assert_eq!(PrimeField::new(p), Err(ModulusError::TooLarge), "{p}");
    }
    assert_eq!(field(P63).modulus(), P63);
    assert_eq!(field(2).modulus(), 2);
}

#[test]
fn values_match_mathematica() {
    let f = field(7);
    let v = |a: Zp| f.to_u64(a);
    let (a, b) = (f.reduce_u64(3), f.reduce_u64(5));
    // FiniteField[7]: 3 + 5, 3 * 5, 3 / 5, 3^-1, 3 + 1, 3 + 1/2.
    assert_eq!(v(f.add(a, b)), 1);
    assert_eq!(v(f.mul(a, b)), 1);
    assert_eq!(v(f.checked_div(a, b).unwrap()), 2);
    assert_eq!(v(f.pow(a, &int(-1)).unwrap()), 5);
    assert_eq!(v(f.add(a, f.one())), 4);
    let half = Rational::new(int(1), int(2)).unwrap();
    assert_eq!(v(f.add(a, f.reduce_rational(&half).unwrap())), 0);
    // Mod[-17, 7], PowerMod[5, -3, 7].
    assert_eq!(v(f.reduce_i64(-17)), 4);
    assert_eq!(v(f.pow(f.reduce_u64(5), &int(-3)).unwrap()), 6);

    let f = field(1_000_003);
    // Mod[-2^70, 1000003], PowerMod[-5, 12345, 1000003],
    // Mod[-123456789 PowerMod[987654321, -1, 1000003], 1000003].
    assert_eq!(f.to_u64(f.reduce(&-int(1 << 70))), 556_101);
    assert_eq!(
        f.to_u64(f.pow(f.reduce_i64(-5), &int(12345)).unwrap()),
        663_457
    );
    let r = Rational::new(int(-123_456_789), int(987_654_321)).unwrap();
    assert_eq!(f.to_u64(f.reduce_rational(&r).unwrap()), 970_986);

    let f = field(P63);
    // Mod[2^70, p], PowerMod[123456789123456789, -1, p], Mod[(p - 1)^2, p],
    // Mod[(2^62 + 12345) (2^62 + 54321), p], PowerMod[2, 2^100, p].
    assert_eq!(f.to_u64(f.reduce(&int(1 << 70))), 3200);
    let x = f.reduce_u64(123_456_789_123_456_789);
    assert_eq!(f.to_u64(f.inv(x).unwrap()), 1_301_361_235_397_016_679);
    let m1 = f.reduce_u64(P63 - 1);
    assert!(f.is_one(f.mul(m1, m1)));
    let (x, y) = (
        f.reduce_u64((1 << 62) + 12345),
        f.reduce_u64((1 << 62) + 54321),
    );
    assert_eq!(f.to_u64(f.mul(x, y)), 2_305_843_009_885_120_172);
    let two = f.reduce_u64(2);
    let big = Integer::from(2).pow(100).unwrap();
    assert_eq!(f.to_u64(f.pow(two, &big).unwrap()), 529_709_292_878_510_287);

    // PowerMod[3, 10^30, 2^61 - 1], PowerMod[3, -10^30, 2^61 - 1],
    // PowerMod[2, -1, 2^61 - 1], PowerMod[123456789, -2^80, 2^62 - 57].
    let f = field(P61);
    let three = f.reduce_u64(3);
    let e = Integer::from(10).pow(30).unwrap();
    assert_eq!(f.to_u64(f.pow(three, &e).unwrap()), 763_497_494_183_106_049);
    assert_eq!(
        f.to_u64(f.pow(three, &-&e).unwrap()),
        543_525_392_582_500_514
    );
    assert_eq!(f.to_u64(f.inv(f.reduce_u64(2)).unwrap()), 1 << 60);
    let f = field(P62);
    let e = -Integer::from(2).pow(80).unwrap();
    assert_eq!(
        f.to_u64(f.pow(f.reduce_u64(123_456_789), &e).unwrap()),
        269_156_725_403_365_112
    );
}

#[test]
fn undefined_results_are_errors() {
    for f in [field(2), field(7), field(P63)] {
        let (zero, one) = (f.zero(), f.one());
        assert_eq!(f.inv(zero), Err(NumError::DivisionByZero));
        assert_eq!(f.checked_div(one, zero), Err(NumError::DivisionByZero));
        assert_eq!(f.checked_div(zero, zero), Err(NumError::Indeterminate));
        assert_eq!(f.pow(zero, &int(0)), Err(NumError::Indeterminate));
        assert_eq!(f.pow(zero, &int(-1)), Err(NumError::DivisionByZero));
        assert_eq!(f.pow(zero, &int(3)), Ok(zero));
        assert_eq!(f.pow(one, &int(0)), Ok(one));
        // p divides the denominator.
        let r = Rational::new(int(1), Integer::from(f.modulus())).unwrap();
        assert_eq!(f.reduce_rational(&r), Err(NumError::DivisionByZero));
    }
    // A reduced fraction whose numerator p divides is 0.
    let f = field(7);
    let r = Rational::new(int(14), int(3)).unwrap();
    assert_eq!(f.reduce_rational(&r), Ok(f.zero()));
}

proptest! {
    #[test]
    fn reduction_is_mod(f in any_field(), n in any_integer()) {
        let p = Integer::from(f.modulus());
        let want = n.rem_floor(&p).unwrap();
        let a = f.reduce(&n);
        prop_assert_eq!(f.to_integer(a), want.clone());
        prop_assert!(f.to_u64(a) < f.modulus());
        if let Some(m) = n.to_i64() {
            prop_assert_eq!(f.reduce_i64(m), a);
        }
        if let Some(m) = n.to_u64() {
            prop_assert_eq!(f.reduce_u64(m), a);
        }
    }

    #[test]
    fn arithmetic_matches_integers(f in any_field(), x in any_integer(), y in any_integer()) {
        let (a, b) = (f.reduce(&x), f.reduce(&y));
        prop_assert_eq!(f.add(a, b), f.reduce(&(&x + &y)));
        prop_assert_eq!(f.sub(a, b), f.reduce(&(&x - &y)));
        prop_assert_eq!(f.mul(a, b), f.reduce(&(&x * &y)));
        prop_assert_eq!(f.neg(a), f.reduce(&-&x));
    }

    #[test]
    fn division_inverts_multiplication(f in any_field(), x in any_integer(), y in any_integer()) {
        let (a, b) = (f.reduce(&x), f.reduce(&y));
        if b.is_zero() {
            prop_assert!(f.inv(b).is_err());
            prop_assert!(f.checked_div(a, b).is_err());
        } else {
            prop_assert!(f.is_one(f.mul(f.inv(b).unwrap(), b)));
            prop_assert_eq!(f.mul(f.checked_div(a, b).unwrap(), b), a);
        }
    }

    #[test]
    fn rationals_reduce_like_their_parts(f in any_field(), r in any_rational()) {
        let (num, den) = (f.reduce(r.numer()), f.reduce(r.denom()));
        match f.reduce_rational(&r) {
            Ok(a) => prop_assert_eq!(f.mul(a, den), num),
            Err(e) => {
                prop_assert!(den.is_zero());
                prop_assert_eq!(e, NumError::DivisionByZero);
            }
        }
    }

    #[test]
    fn small_powers_match_integers(f in any_field(), x in any_integer(), n in 0u64..40) {
        let a = f.reduce(&x);
        match f.pow(a, &Integer::from(n)) {
            Ok(y) => prop_assert_eq!(y, f.reduce(&x.pow(n).unwrap())),
            Err(e) => {
                prop_assert!(a.is_zero() && n == 0);
                prop_assert_eq!(e, NumError::Indeterminate);
            }
        }
    }

    #[test]
    fn powers_add_exponents(
        f in any_field(),
        x in any_integer(),
        m in any_integer(),
        n in any_integer(),
    ) {
        // a^m a^n = a^(m+n) and (a^m)^-1 = a^-m, for exponents of any size
        // and sign.
        // 0 has no negative powers: use -1 instead (often hit for small p).
        let a = match f.reduce(&x) {
            a if a.is_zero() => f.neg(f.one()),
            a => a,
        };
        let (am, an) = (f.pow(a, &m).unwrap(), f.pow(a, &n).unwrap());
        prop_assert_eq!(f.mul(am, an), f.pow(a, &(&m + &n)).unwrap());
        prop_assert_eq!(f.inv(am).unwrap(), f.pow(a, &-&m).unwrap());
    }
}

proptest! {
    #[test]
    fn montgomery_matches_plain_arithmetic(
        m in (1u64..1 << 62).prop_map(|k| 2 * k + 1),
        a in any::<u64>(),
        b in any::<u64>(),
        e in any::<u64>(),
    ) {
        // Any odd modulus below 2^63, not only primes, and the extremes.
        for m in [m, 3, (1 << 63) - 1] {
            let mont = Montgomery::new(m);
            let (x, y) = (mont.enter(a), mont.enter(b));
            prop_assert!(x < m && y < m);
            prop_assert_eq!(mont.leave(x), a % m);
            prop_assert_eq!(mont.leave(mont.mul(x, y)), mul_mod(a % m, b % m, m));
            prop_assert_eq!(mont.leave(mont.pow(x, e)), pow_mod(a % m, e, m));
        }
    }

    #[test]
    fn primality_paths_agree(n in (19u64..1 << 62).prop_map(|k| 2 * k + 1)) {
        // The Montgomery path (below 2^63) against the plain one.
        const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
        let small_factor = BASES.iter().any(|&q| n % q == 0);
        let plain = !small_factor
            && miller_rabin(n, BASES, 1, n - 1, |a, e| pow_mod(a, e, n), |x| mul_mod(x, x, n));
        prop_assert_eq!(is_prime(n), plain);
    }
}
