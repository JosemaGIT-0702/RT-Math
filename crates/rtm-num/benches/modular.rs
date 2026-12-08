// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of prime fields and the tools of modular algorithms.
//!
//! `field_mul` times `PrimeField::mul`, which works in Montgomery form, next
//! to the plain way: the 128-bit product and its remainder. The plain way is
//! what `Zp` used before; it is kept here to show the difference.

use std::hint::black_box;

use divan::{AllocProfiler, Bencher};
use rtm_num::{Integer, PrimeField, Rational, Zp};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

/// The largest prime below 2^63.
const P: u64 = (1 << 63) - 25;

/// Length of the multiplication chains and dot products.
const N: usize = 1000;

/// Pseudo-random values below `P`, the same on every run.
fn values(n: usize, seed: u64) -> Vec<u64> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            // SplitMix64.
            s = s.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (z ^ (z >> 31)) % P
        })
        .collect()
}

/// `a * b mod p` the plain way: a 128-bit product and its remainder, which
/// is a library call on most 64-bit targets. `p` is only known at run time,
/// as in a real field: a constant `p` would let the compiler replace the
/// division by a multiplication.
#[inline]
fn mul_rem(a: u64, b: u64, p: u64) -> u64 {
    ((u128::from(a) * u128::from(b)) % u128::from(p)) as u64
}

/// Field multiplication: our `PrimeField::mul` next to the plain way.
mod field_mul {
    use super::*;

    /// The plain way agrees with `PrimeField::mul`.
    fn check() {
        let f = PrimeField::new(P).unwrap();
        for (&a, &b) in values(N, 1).iter().zip(&values(N, 2)) {
            let ours = f.to_u64(f.mul(f.reduce_u64(a), f.reduce_u64(b)));
            assert_eq!(mul_rem(a, b, P), ours);
        }
    }

    /// `x = x * y` 1000 times: each product waits for the previous one.
    #[divan::bench]
    fn chain_prime_field(b: Bencher) {
        let f = PrimeField::new(P).unwrap();
        let (x, y) = (f.reduce_u64(values(1, 3)[0]), f.reduce_u64(values(1, 4)[0]));
        b.bench_local(|| {
            let mut x: Zp = black_box(x);
            for _ in 0..N {
                x = f.mul(x, y);
            }
            x
        });
    }

    #[divan::bench]
    fn chain_u128_rem(b: Bencher) {
        check();
        let (x, y) = (values(1, 3)[0], values(1, 4)[0]);
        let p = black_box(P);
        b.bench_local(|| {
            let mut x = black_box(x);
            for _ in 0..N {
                x = mul_rem(x, y, p);
            }
            x
        });
    }

    /// The machine product modulo 2^64, as a floor.
    #[divan::bench]
    fn chain_wrapping_u64(b: Bencher) {
        let (x, y) = (values(1, 3)[0], values(1, 4)[0]);
        b.bench_local(|| {
            let mut x = black_box(x);
            for _ in 0..N {
                x = x.wrapping_mul(y);
            }
            x
        });
    }

    /// `sum a_i b_i` over 1000 pairs: independent products.
    #[divan::bench]
    fn dot_prime_field(b: Bencher) {
        let f = PrimeField::new(P).unwrap();
        let xs: Vec<Zp> = values(N, 5).into_iter().map(|v| f.reduce_u64(v)).collect();
        let ys: Vec<Zp> = values(N, 6).into_iter().map(|v| f.reduce_u64(v)).collect();
        b.bench_local(|| {
            black_box(&xs)
                .iter()
                .zip(black_box(&ys))
                .fold(f.zero(), |s, (&x, &y)| f.add(s, f.mul(x, y)))
        });
    }

    #[divan::bench]
    fn dot_u128_rem(b: Bencher) {
        let (xs, ys) = (values(N, 5), values(N, 6));
        let p = black_box(P);
        b.bench_local(|| {
            black_box(&xs)
                .iter()
                .zip(black_box(&ys))
                .fold(0, |s, (&x, &y)| {
                    let s = s + mul_rem(x, y, p);
                    if s >= p { s - p } else { s }
                })
        });
    }
}

/// The other field operations.
mod field {
    use super::*;

    fn setup() -> (PrimeField, Zp) {
        let f = PrimeField::new(P).unwrap();
        (f, f.reduce_u64(values(1, 7)[0]))
    }

    #[divan::bench]
    fn add(b: Bencher) {
        let (f, x) = setup();
        b.bench_local(|| f.add(black_box(x), black_box(x)));
    }

    #[divan::bench]
    fn inv(b: Bencher) {
        let (f, x) = setup();
        b.bench_local(|| f.inv(black_box(x)));
    }

    /// `x^(2^100)`: the exponent is reduced modulo p - 1 first.
    #[divan::bench]
    fn pow_big_exponent(b: Bencher) {
        let (f, x) = setup();
        let e = Integer::from(2).pow(100).unwrap();
        b.bench_local(|| f.pow(black_box(x), black_box(&e)));
    }

    #[divan::bench]
    fn reduce_small_integer(b: Bencher) {
        let (f, _) = setup();
        let n = Integer::from(-1_234_567_890_123_i64);
        b.bench_local(|| f.reduce(black_box(&n)));
    }

    /// An integer of 4096 bits.
    #[divan::bench]
    fn reduce_big_integer(b: Bencher) {
        let (f, _) = setup();
        let n = Integer::from(3).pow(2584).unwrap();
        b.bench_local(|| f.reduce(black_box(&n)));
    }

    #[divan::bench]
    fn reduce_small_rational(b: Bencher) {
        let (f, _) = setup();
        let r = Rational::new(Integer::from(-22), Integer::from(7)).unwrap();
        b.bench_local(|| f.reduce_rational(black_box(&r)));
    }

    /// Checking that the modulus is a prime.
    #[divan::bench]
    fn new_field(b: Bencher) {
        b.bench_local(|| PrimeField::new(black_box(P)));
    }

    /// The first 100 primes below 2^63.
    #[divan::bench]
    fn largest_100_primes(b: Bencher) {
        b.bench_local(|| PrimeField::largest().take(100).last());
    }
}

/// A rational with parts of about `bits` bits.
fn rational(bits: u32) -> Rational {
    let a = Integer::from(3).pow(u64::from(bits) * 1000 / 1585).unwrap() + Integer::from(1);
    let b = Integer::from(7).pow(u64::from(bits) * 1000 / 2807).unwrap();
    Rational::new(-a, b).unwrap()
}

/// Rebuilding a rational from its images, as a modular algorithm does.
mod reconstruction {
    use super::*;

    /// Images of a rational with `bits`-bit parts modulo enough primes.
    fn images(bits: u32) -> Vec<(Integer, Integer)> {
        let r = rational(bits);
        let primes = (2 * bits as usize + 1).div_ceil(62) + 1;
        PrimeField::largest()
            .take(primes)
            .map(|f| {
                let image = f.to_integer(f.reduce_rational(&r).unwrap());
                (image, Integer::from(f.modulus()))
            })
            .collect()
    }

    /// Chinese remainders, one prime at a time.
    #[divan::bench(args = [1000, 10_000, 100_000])]
    fn chinese_remainder_incremental(b: Bencher, bits: u32) {
        let images = images(bits);
        b.bench_local(|| {
            let (mut x, mut m) = (Integer::ZERO, Integer::ONE);
            for (r, p) in black_box(&images) {
                x = Integer::chinese_remainder([(&x, &m), (r, p)])
                    .unwrap()
                    .unwrap();
                m = &m * p;
            }
            x
        });
    }

    /// Chinese remainders, all primes in one call.
    #[divan::bench(args = [1000, 10_000, 100_000])]
    fn chinese_remainder_at_once(b: Bencher, bits: u32) {
        let images = images(bits);
        b.bench_local(|| {
            Integer::chinese_remainder(black_box(&images).iter().map(|(r, p)| (r, p)))
        });
    }

    #[divan::bench(args = [1000, 10_000, 100_000])]
    fn reconstruct(b: Bencher, bits: u32) {
        let images = images(bits);
        let x = Integer::chinese_remainder(images.iter().map(|(r, p)| (r, p)))
            .unwrap()
            .unwrap();
        let m = images.iter().fold(Integer::ONE, |m, (_, p)| &m * p);
        assert_eq!(Rational::reconstruct(&x, &m), Ok(Some(rational(bits))));
        b.bench_local(|| Rational::reconstruct(black_box(&x), black_box(&m)));
    }
}
