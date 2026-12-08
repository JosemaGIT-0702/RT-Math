// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use crate::test_util::{any_integer, any_rational};
use crate::{Integer, ModulusError, PrimeField, Rational};

fn int(n: i128) -> Integer {
    Integer::from(n)
}

fn ints(v: &[i128]) -> Vec<Integer> {
    v.iter().map(|&n| int(n)).collect()
}

fn q(a: i128, b: i128) -> Rational {
    Rational::new(int(a), int(b)).unwrap()
}

type Crt = Result<Option<Integer>, ModulusError>;

fn crt(r: &[i128], m: &[i128]) -> Crt {
    assert_eq!(r.len(), m.len());
    Integer::chinese_remainder(ints(r).iter().zip(&ints(m)))
}

#[test]
fn chinese_remainder_matches_mathematica() {
    // ChineseRemainder[...] for each case.
    assert_eq!(crt(&[2, 3], &[3, 5]), Ok(Some(int(8))));
    assert_eq!(crt(&[-1, 7], &[3, 5]), Ok(Some(int(2))));
    assert_eq!(crt(&[1, 3], &[4, 6]), Ok(Some(int(9))));
    assert_eq!(crt(&[5], &[7]), Ok(Some(int(5))));
    assert_eq!(crt(&[9], &[7]), Ok(Some(int(2))));
    assert_eq!(crt(&[1, 1], &[1, 1]), Ok(Some(int(0))));
    let big = [int(1 << 70) + int(1), Integer::from(3).pow(50).unwrap()];
    let zeros = [int(0), int(0)];
    assert_eq!(
        Integer::chinese_remainder(zeros.iter().zip(&big)),
        Ok(Some(int(0)))
    );
    // Unevaluated in Mathematica. No solution:
    assert_eq!(crt(&[1, 2], &[4, 6]), Ok(None));
    // Invalid input, which is an error here, even after a disagreement:
    assert_eq!(crt(&[1, 2], &[0, 3]), Err(ModulusError::NotPositive));
    assert_eq!(crt(&[1, 2], &[-3, 5]), Err(ModulusError::NotPositive));
    assert_eq!(crt(&[1, 2, 0], &[4, 6, -1]), Err(ModulusError::NotPositive));
    assert_eq!(crt(&[], &[]), Err(ModulusError::NoModuli));
}

#[test]
fn reconstruction_of_small_cases() {
    let rec = |x: i128, m: i128| Rational::reconstruct(&int(x), &int(m)).unwrap();
    // 1/3 = 13 (mod 19), and N = floor(sqrt(9)) = 3 allows it.
    assert_eq!(rec(13, 19), Some(q(1, 3)));
    // Any representative of the residue works.
    assert_eq!(rec(13 - 5 * 19, 19), Some(q(1, 3)));
    // 1/3 = 5 (mod 7), but N = 1 is too small for it, and nothing else
    // within N = 1 has residue 5.
    assert_eq!(rec(5, 7), None);
    // -1/2 = 9 (mod 19).
    assert_eq!(rec(9, 19), Some(q(-1, 2)));
    // 0, down to the smallest modulus allowed.
    assert_eq!(rec(0, 19), Some(q(0, 1)));
    assert_eq!(rec(0, 3), Some(q(0, 1)));
    assert_eq!(rec(1, 3), Some(q(1, 1)));
    // m = 18 gives N = 2: 3/1 is too large, and the only denominator within
    // N that is coprime to 18 is 1.
    assert_eq!(rec(3, 18), None);
    // Residue 4 modulo 18: Euclid stops at 2 = -4 * 4 (mod 18), and the
    // denominator 4 is beyond N = 2.
    assert_eq!(rec(4, 18), None);
}

#[test]
fn reconstruction_needs_a_modulus_of_at_least_3() {
    let rec = |x: i128, m: i128| Rational::reconstruct(&int(x), &int(m));
    // Moduli 1 and 2 give the bound N = 0, which allows no denominator.
    assert_eq!(rec(0, 1), Err(ModulusError::TooSmall));
    assert_eq!(rec(5, 1), Err(ModulusError::TooSmall));
    assert_eq!(rec(1, 2), Err(ModulusError::TooSmall));
    assert_eq!(rec(1, 0), Err(ModulusError::NotPositive));
    assert_eq!(rec(1, -7), Err(ModulusError::NotPositive));
    let huge = -Integer::from(2).pow(100).unwrap();
    assert_eq!(
        Rational::reconstruct(&int(1), &huge),
        Err(ModulusError::NotPositive)
    );
}

#[test]
fn primes_start_at_the_largest() {
    // 2^63 - NextPrime[2^63, -k] for k = 1 ... 6.
    let gaps = [25, 165, 259, 301, 375, 387];
    let primes: Vec<u64> = PrimeField::largest().take(6).map(|f| f.modulus()).collect();
    let want: Vec<u64> = gaps.iter().map(|g| (1u64 << 63) - g).collect();
    assert_eq!(primes, want);
}

#[test]
fn modular_workflow_recovers_large_rationals() {
    // A rational with 300-bit parts, rebuilt from its images modulo the
    // largest primes. It needs 2 * 300 + 1 bits of modulus: 10 primes of 63
    // bits. With fewer, the bound is below its parts, so it cannot appear.
    let a = Integer::from(3).pow(189).unwrap() + int(1);
    let b = Integer::from(7).pow(106).unwrap();
    let r = Rational::new(-a, b).unwrap();
    let (mut x, mut m) = (Integer::ZERO, Integer::ONE);
    for (k, f) in (1..).zip(first_primes().iter().take(12)) {
        let image = f.to_integer(f.reduce_rational(&r).unwrap());
        let p = Integer::from(f.modulus());
        x = Integer::chinese_remainder([(&x, &m), (&image, &p)])
            .unwrap()
            .unwrap();
        m = &m * &p;
        let found = Rational::reconstruct(&x, &m).unwrap();
        if k >= 10 {
            assert_eq!(found, Some(r.clone()), "{k} primes");
        } else {
            assert_ne!(found, Some(r.clone()), "{k} primes are too few");
        }
    }
}

/// Moduli for the property tests: small ones (shared factors are common),
/// and big ones.
fn any_modulus() -> impl Strategy<Value = Integer> {
    prop_oneof![
        (1i64..40).prop_map(Integer::from),
        any_integer().prop_map(|n| n.abs() + Integer::ONE),
    ]
}

proptest! {
    #[test]
    fn chinese_remainder_solves_the_system(
        system in prop::collection::vec((any_integer(), any_modulus()), 1..5),
    ) {
        let (residues, moduli): (Vec<_>, Vec<_>) = system.into_iter().unzip();
        let lcm = moduli.iter().fold(Integer::ONE, |l, m| l.lcm(m));
        match Integer::chinese_remainder(residues.iter().zip(&moduli)).unwrap() {
            Some(x) => {
                prop_assert!(!x.is_negative() && x < lcm);
                for (r, m) in residues.iter().zip(&moduli) {
                    prop_assert_eq!(x.rem_floor(m).unwrap(), r.rem_floor(m).unwrap());
                }
            }
            None => {
                // A system has a solution exactly when every pair agrees
                // modulo the gcd of their moduli.
                let agree = |i: usize, j: usize| {
                    let g = moduli[i].gcd(&moduli[j]);
                    residues[i].rem_floor(&g).unwrap() == residues[j].rem_floor(&g).unwrap()
                };
                let n = residues.len();
                prop_assert!((0..n).any(|i| (0..n).any(|j| !agree(i, j))));
            }
        }
    }

    #[test]
    fn moduli_that_are_not_positive_are_errors(
        system in prop::collection::vec((any_integer(), any_integer()), 0..5),
    ) {
        let result = Integer::chinese_remainder(system.iter().map(|(r, m)| (r, m)));
        if system.iter().any(|(_, m)| !m.is_positive()) {
            prop_assert_eq!(result, Err(ModulusError::NotPositive));
        } else if system.is_empty() {
            prop_assert_eq!(result, Err(ModulusError::NoModuli));
        } else {
            prop_assert!(result.is_ok());
        }
    }

    #[test]
    fn chinese_remainder_finds_a_known_solution(
        x in any_integer(),
        moduli in prop::collection::vec(any_modulus(), 1..5),
        shifts in prop::collection::vec(any_integer(), 5),
    ) {
        // Residues of one x, each moved by a multiple of its modulus.
        let residues: Vec<Integer> = moduli
            .iter()
            .zip(&shifts)
            .map(|(m, k)| &x + &(m * k))
            .collect();
        let lcm = moduli.iter().fold(Integer::ONE, |l, m| l.lcm(m));
        prop_assert_eq!(
            Integer::chinese_remainder(residues.iter().zip(&moduli)),
            Ok(Some(x.rem_floor(&lcm).unwrap()))
        );
    }

    #[test]
    fn reconstruction_recovers_rationals_within_the_bound(
        r in any_rational(),
        extra in 0usize..3,
    ) {
        // Images modulo primes until 2 max(|a|, b)^2 < m, plus a few more.
        let s = r.numer().abs().max(r.denom().clone());
        let bound = &(&s * &s) * &int(2);
        let (mut x, mut m) = (Integer::ZERO, Integer::ONE);
        let mut more = extra;
        for f in first_primes() {
            let Ok(a) = f.reduce_rational(&r) else {
                continue; // p divides the denominator
            };
            let p = Integer::from(f.modulus());
            let image = f.to_integer(a);
            x = Integer::chinese_remainder([(&x, &m), (&image, &p)])
                .unwrap()
                .unwrap();
            m = &m * &p;
            if m > bound {
                if more == 0 {
                    break;
                }
                more -= 1;
            }
        }
        prop_assert!(m > bound, "not enough primes");
        prop_assert_eq!(Rational::reconstruct(&x, &m), Ok(Some(r)));
    }

    #[test]
    fn reconstructions_are_within_the_bound(x in any_integer(), m in any_modulus()) {
        // Whatever comes back is a fraction a/b within the bound whose
        // residue is x.
        let found = Rational::reconstruct(&x, &m);
        if m < int(3) {
            prop_assert_eq!(found, Err(ModulusError::TooSmall));
        } else if let Some(r) = found.unwrap() {
            let (a, b) = (r.numer(), r.denom());
            let n = &(&m - &Integer::ONE).div_floor(&int(2)).unwrap();
            prop_assert!(&(a * a) <= n && &(b * b) <= n);
            prop_assert!(b.gcd(&m).is_one());
            prop_assert_eq!((b * &x).rem_floor(&m).unwrap(), a.rem_floor(&m).unwrap());
        }
    }
}

/// The first primes of [`PrimeField::largest`], computed once.
fn first_primes() -> &'static [PrimeField] {
    static PRIMES: std::sync::OnceLock<Vec<PrimeField>> = std::sync::OnceLock::new();
    PRIMES.get_or_init(|| PrimeField::largest().take(20).collect())
}
