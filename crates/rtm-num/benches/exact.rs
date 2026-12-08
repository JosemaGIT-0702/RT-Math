// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of the exact numbers: `Integer`, `Rational` and `Number`.
//!
//! Each group times our type next to the machine type (`i64`) and the raw
//! backend (`dashu`) it wraps, so the cost of the wrapper and the gain of the
//! small-value fast path are both visible. The allocation columns check that
//! small values never touch the heap.

use std::hint::black_box;

use dashu_int::IBig;
use dashu_int::ops::UnsignedAbs;
use dashu_ratio::RBig;
use divan::{AllocProfiler, Bencher};
use rtm_num::{Integer, Number, Rational};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

/// `3^k` with about `bits` bits, as our type and as the backend's.
fn big(bits: u32) -> (Integer, IBig) {
    let k = u64::from(bits) * 1000 / 1585; // log2(3) = 1.585
    (
        Integer::from(3).pow(k).unwrap() + Integer::from(1),
        IBig::from(3u8).pow(k as usize) + IBig::ONE,
    )
}

/// `7^k + 2` with about `bits` bits: coprime to [`big`]'s values, so a gcd
/// runs all the way down.
fn other_big(bits: u32) -> (Integer, IBig) {
    let k = u64::from(bits) * 1000 / 2807; // log2(7) = 2.807
    (
        Integer::from(7).pow(k).unwrap() + Integer::from(2),
        IBig::from(7u8).pow(k as usize) + IBig::from(2u8),
    )
}

/// Operations on values that fit in a machine word.
mod small_integer {
    use super::*;

    const A: i64 = 1_234_567_891;
    const B: i64 = -987_654_321;

    #[divan::bench]
    fn add_i64() -> Option<i64> {
        black_box(A).checked_add(black_box(B))
    }

    #[divan::bench]
    fn add_integer(b: Bencher) {
        let (x, y) = (Integer::from(A), Integer::from(B));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench]
    fn add_dashu(b: Bencher) {
        let (x, y) = (IBig::from(A), IBig::from(B));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench]
    fn mul_i64() -> Option<i64> {
        black_box(A).checked_mul(black_box(B))
    }

    #[divan::bench]
    fn mul_integer(b: Bencher) {
        let (x, y) = (Integer::from(A), Integer::from(B));
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    #[divan::bench]
    fn mul_dashu(b: Bencher) {
        let (x, y) = (IBig::from(A), IBig::from(B));
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    #[divan::bench]
    fn div_rem_floor_i64() -> (i64, i64) {
        let (a, b) = (black_box(A), black_box(B));
        (a.div_euclid(b), a.rem_euclid(b))
    }

    #[divan::bench]
    fn div_rem_floor_integer(b: Bencher) {
        let (x, y) = (Integer::from(A), Integer::from(B));
        b.bench_local(|| black_box(&x).div_rem_floor(black_box(&y)));
    }

    #[divan::bench]
    fn gcd_integer(b: Bencher) {
        let (x, y) = (Integer::from(A), Integer::from(B));
        b.bench_local(|| black_box(&x).gcd(black_box(&y)));
    }

    /// `i64::MAX + 1`: the result no longer fits, and goes to the heap.
    #[divan::bench]
    fn add_overflowing_to_big(b: Bencher) {
        let (x, y) = (Integer::from(i64::MAX), Integer::from(1));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }
}

/// Operations on big values, where our type should cost what the backend
/// costs.
mod big_integer {
    use super::*;

    const BITS: [u32; 4] = [256, 4096, 65_536, 1 << 20];

    #[divan::bench(args = BITS)]
    fn mul_integer(b: Bencher, bits: u32) {
        let ((x, _), (y, _)) = (big(bits), other_big(bits));
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    #[divan::bench(args = BITS)]
    fn mul_dashu(b: Bencher, bits: u32) {
        let ((_, x), (_, y)) = (big(bits), other_big(bits));
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    #[divan::bench(args = BITS)]
    fn add_integer(b: Bencher, bits: u32) {
        let ((x, _), (y, _)) = (big(bits), other_big(bits));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench(args = BITS)]
    fn add_dashu(b: Bencher, bits: u32) {
        let ((_, x), (_, y)) = (big(bits), other_big(bits));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench(args = [256, 4096, 65_536])]
    fn gcd_integer(b: Bencher, bits: u32) {
        let ((x, _), (y, _)) = (big(bits), other_big(bits));
        b.bench_local(|| black_box(&x).gcd(black_box(&y)));
    }

    #[divan::bench(args = [256, 4096, 65_536])]
    fn div_rem_floor_integer(b: Bencher, bits: u32) {
        let ((x, _), (y, _)) = (big(2 * bits), other_big(bits));
        b.bench_local(|| black_box(&x).div_rem_floor(black_box(&y)));
    }

    /// Printing and reading back a number of about 10^4 decimal digits.
    #[divan::bench]
    fn to_decimal_string(b: Bencher) {
        let (x, _) = big(33_220);
        b.bench_local(|| black_box(&x).to_string());
    }

    #[divan::bench]
    fn from_decimal_string(b: Bencher) {
        let s = big(33_220).0.to_string();
        b.bench_local(|| black_box(&s).parse::<Integer>());
    }
}

/// Fractions: our `Rational` keeps small parts on the `i64` path, where the
/// backend's `RBig` always uses its own big integers.
mod rational {
    use super::*;

    fn q(a: i64, b: i64) -> Rational {
        Rational::new(Integer::from(a), Integer::from(b)).unwrap()
    }

    fn rbig(a: i64, b: i64) -> RBig {
        RBig::from_parts(IBig::from(a), dashu_int::UBig::from(b as u64))
    }

    #[divan::bench]
    fn add_small_rational(b: Bencher) {
        let (x, y) = (q(1, 3), q(1, 6));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench]
    fn add_small_dashu(b: Bencher) {
        let (x, y) = (rbig(1, 3), rbig(1, 6));
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench]
    fn mul_small_rational(b: Bencher) {
        let (x, y) = (q(-22, 7), q(35, 66));
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    #[divan::bench]
    fn mul_small_dashu(b: Bencher) {
        let (x, y) = (rbig(-22, 7), rbig(35, 66));
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    /// Fractions with parts of about 1000 bits.
    #[divan::bench]
    fn add_big_rational(b: Bencher) {
        let ((n1, _), (d1, _)) = (big(1000), other_big(1000));
        let ((n2, _), (d2, _)) = (big(900), other_big(1100));
        let (x, y) = (
            Rational::new(n1, d1).unwrap(),
            Rational::new(n2, d2).unwrap(),
        );
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench]
    fn add_big_dashu(b: Bencher) {
        let ((_, n1), (_, d1)) = (big(1000), other_big(1000));
        let ((_, n2), (_, d2)) = (big(900), other_big(1100));
        let x = RBig::from_parts(n1, d1.unsigned_abs());
        let y = RBig::from_parts(n2, d2.unsigned_abs());
        b.bench_local(|| black_box(&x) + black_box(&y));
    }
}

/// `Number` dispatches on the type of its operands: this is that cost.
mod number {
    use super::*;

    #[divan::bench]
    fn add_integers(b: Bencher) {
        let (x, y) = (
            Number::from(Integer::from(12345)),
            Number::from(Integer::from(678)),
        );
        b.bench_local(|| black_box(&x).checked_add(black_box(&y)));
    }

    #[divan::bench]
    fn add_integer_and_rational(b: Bencher) {
        let x = Number::from(Integer::from(2));
        let y = Number::from(Rational::new(Integer::from(1), Integer::from(3)).unwrap());
        b.bench_local(|| black_box(&x).checked_add(black_box(&y)));
    }

    /// `1/2 + 1/2 = 1`: a rational result that becomes an `Integer`.
    #[divan::bench]
    fn add_rationals_to_integer(b: Bencher) {
        let x = Number::from(Rational::new(Integer::from(1), Integer::from(2)).unwrap());
        b.bench_local(|| black_box(&x).checked_add(black_box(&x)));
    }
}
