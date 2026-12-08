// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of `Real`: machine reals next to `f64`, and big reals next to
//! the raw backend (`dashu-float`) at the same precision.
//!
//! Our big-real addition is correctly rounded (the backend's is not: it can
//! return one bit too many), and our text conversions are correctly rounded
//! and shortest, so some of the cost difference buys correctness.

use std::hint::black_box;

use dashu_float::FBig;
use dashu_float::round::mode::HalfEven;
use divan::{AllocProfiler, Bencher};
use rtm_num::{Integer, Precision, Rational, Real};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

type F = FBig<HalfEven, 2>;

/// Decimal digits of precision for the big-real benchmarks.
const DIGITS: [u32; 4] = [30, 300, 3000, 30_000];

fn q(a: i64, b: i64) -> Rational {
    Rational::new(Integer::from(a), Integer::from(b)).unwrap()
}

/// `1/3` and `22/7` at `digits` digits, as our type and as the backend's.
fn operands(digits: u32) -> ((Real, Real), (F, F)) {
    let p = Precision::from_digits(f64::from(digits)).unwrap();
    let ours = (
        Real::from_rational(&q(1, 3), p),
        Real::from_rational(&q(22, 7), p),
    );
    let bits = p.bits() as usize;
    let one = |n: u8| F::from(n).with_precision(bits).value();
    let theirs = (one(1) / one(3), one(22) / one(7));
    (ours, theirs)
}

mod machine {
    use super::*;

    #[divan::bench]
    fn add_f64() -> f64 {
        black_box(1.0 / 3.0) + black_box(22.0 / 7.0)
    }

    #[divan::bench]
    fn add_real(b: Bencher) {
        let (x, y) = (
            Real::from_f64(1.0 / 3.0).unwrap(),
            Real::from_f64(22.0 / 7.0).unwrap(),
        );
        b.bench_local(|| black_box(&x).checked_add(black_box(&y)));
    }

    #[divan::bench]
    fn mul_real(b: Bencher) {
        let (x, y) = (
            Real::from_f64(1.0 / 3.0).unwrap(),
            Real::from_f64(22.0 / 7.0).unwrap(),
        );
        b.bench_local(|| black_box(&x).checked_mul(black_box(&y)));
    }

    #[divan::bench]
    fn to_string_f64() -> String {
        black_box(1.0f64 / 3.0).to_string()
    }

    #[divan::bench]
    fn to_string_real(b: Bencher) {
        let x = Real::from_f64(1.0 / 3.0).unwrap();
        b.bench_local(|| black_box(&x).to_string());
    }

    #[divan::bench]
    fn parse_f64() -> Result<f64, std::num::ParseFloatError> {
        black_box("0.3333333333333333").parse::<f64>()
    }

    #[divan::bench]
    fn parse_real() -> Result<Real, rtm_num::ParseNumberError> {
        black_box("0.3333333333333333").parse::<Real>()
    }
}

mod big {
    use super::*;

    #[divan::bench(args = DIGITS)]
    fn add_real(b: Bencher, digits: u32) {
        let ((x, y), _) = operands(digits);
        b.bench_local(|| black_box(&x).checked_add(black_box(&y)));
    }

    #[divan::bench(args = DIGITS)]
    fn add_dashu(b: Bencher, digits: u32) {
        let (_, (x, y)) = operands(digits);
        b.bench_local(|| black_box(&x) + black_box(&y));
    }

    #[divan::bench(args = DIGITS)]
    fn mul_real(b: Bencher, digits: u32) {
        let ((x, y), _) = operands(digits);
        b.bench_local(|| black_box(&x).checked_mul(black_box(&y)));
    }

    #[divan::bench(args = DIGITS)]
    fn mul_dashu(b: Bencher, digits: u32) {
        let (_, (x, y)) = operands(digits);
        b.bench_local(|| black_box(&x) * black_box(&y));
    }

    #[divan::bench(args = DIGITS)]
    fn div_real(b: Bencher, digits: u32) {
        let ((x, y), _) = operands(digits);
        b.bench_local(|| black_box(&x).checked_div(black_box(&y)));
    }

    #[divan::bench(args = DIGITS)]
    fn div_dashu(b: Bencher, digits: u32) {
        let (_, (x, y)) = operands(digits);
        b.bench_local(|| black_box(&x) / black_box(&y));
    }

    /// `x + 1/7`: an exact operand, rounded once into the real's precision.
    #[divan::bench(args = DIGITS)]
    fn add_exact_rational(b: Bencher, digits: u32) {
        let ((x, _), _) = operands(digits);
        let (x, r) = (rtm_num::Number::from(x), rtm_num::Number::from(q(1, 7)));
        b.bench_local(|| black_box(&x).checked_add(black_box(&r)));
    }

    /// `sqrt(22/7)`, correctly rounded.
    #[divan::bench(args = DIGITS)]
    fn sqrt_real(b: Bencher, digits: u32) {
        let ((_, y), _) = operands(digits);
        let half = q(1, 2);
        b.bench_local(|| black_box(&y).pow(black_box(&half)));
    }

    /// `(22/7)^1000`, correctly rounded.
    #[divan::bench(args = DIGITS)]
    fn pow_1000_real(b: Bencher, digits: u32) {
        let ((_, y), _) = operands(digits);
        let n = Rational::from(Integer::from(1000));
        b.bench_local(|| black_box(&y).pow(black_box(&n)));
    }

    /// The shortest decimal text that reads back as the same value.
    #[divan::bench(args = DIGITS)]
    fn to_string_real(b: Bencher, digits: u32) {
        let ((x, _), _) = operands(digits);
        b.bench_local(|| black_box(&x).to_string());
    }

    /// The backend's own decimal conversion, for comparison. It is slow
    /// (seconds at 3000 digits), so only the small sizes run.
    #[divan::bench(args = [30, 300])]
    fn to_string_dashu(b: Bencher, digits: u32) {
        let (_, (x, _)) = operands(digits);
        b.bench_local(|| black_box(&x).to_decimal().value().to_string());
    }

    /// Reading a literal such as ``0.333…3`30``, correctly rounded.
    #[divan::bench(args = DIGITS)]
    fn parse_real(b: Bencher, digits: u32) {
        let s = format!("0.{}`{digits}", "3".repeat(digits as usize));
        b.bench_local(|| black_box(&s).parse::<Real>());
    }
}
