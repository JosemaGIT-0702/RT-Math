// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of the elementary functions of machine numbers, next to the
//! raw `libm` functions they use and the platform's (`std`).

use std::hint::black_box;

use divan::{AllocProfiler, Bencher};
use rtm_num::{NumError, Number, Rational};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

fn n(text: &str) -> Number {
    text.parse().unwrap()
}

fn z(re: &str, im: &str) -> Number {
    Number::complex(n(re), n(im)).unwrap()
}

type F = fn(&Number) -> Result<Option<Number>, NumError>;

/// `f(x)`, with `x` made outside the timing.
fn unary(b: Bencher, x: Number, f: F) {
    b.bench(|| f(black_box(&x)));
}

/// `x^y`, with `x` and `y` made outside the timing.
fn power(b: Bencher, x: Number, y: Number) {
    b.bench(|| black_box(&x).pow(black_box(&y)));
}

mod real {
    use super::*;

    #[divan::bench]
    fn exp(b: Bencher) {
        unary(b, n("1.5"), Number::exp);
    }

    #[divan::bench]
    fn exp_libm() -> f64 {
        libm::exp(black_box(1.5))
    }

    #[divan::bench]
    fn exp_std() -> f64 {
        black_box(1.5f64).exp()
    }

    #[divan::bench]
    fn ln(b: Bencher) {
        unary(b, n("1.5"), Number::ln);
    }

    #[divan::bench]
    fn sin(b: Bencher) {
        unary(b, n("1.5"), Number::sin);
    }

    #[divan::bench]
    fn sin_libm() -> f64 {
        libm::sin(black_box(1.5))
    }

    #[divan::bench]
    fn tan(b: Bencher) {
        unary(b, n("1.5"), Number::tan);
    }

    /// Beyond the `f64` range: a big real with 53 bits.
    #[divan::bench]
    fn exp_1000(b: Bencher) {
        unary(b, n("1000."), Number::exp);
    }
}

mod complex {
    use super::*;

    #[divan::bench]
    fn exp(b: Bencher) {
        unary(b, z("1.5", "2.5"), Number::exp);
    }

    #[divan::bench]
    fn ln(b: Bencher) {
        unary(b, z("1.5", "2.5"), Number::ln);
    }

    #[divan::bench]
    fn sin(b: Bencher) {
        unary(b, z("1.5", "2.5"), Number::sin);
    }

    #[divan::bench]
    fn tan(b: Bencher) {
        unary(b, z("1.5", "2.5"), Number::tan);
    }
}

mod pow {
    use super::*;

    /// `2^0.5`.
    #[divan::bench]
    fn exact_base(b: Bencher) {
        power(b, n("2"), n("0.5"));
    }

    /// `2.^0.5`.
    #[divan::bench]
    fn machine(b: Bencher) {
        power(b, n("2."), n("0.5"));
    }

    #[divan::bench]
    fn libm() -> f64 {
        libm::pow(black_box(2.0), black_box(0.5))
    }

    /// `(-8.)^(1/3)`.
    #[divan::bench]
    fn negative_root(b: Bencher) {
        let third = Number::from(Rational::new(1.into(), 3.into()).unwrap());
        power(b, n("-8."), third);
    }

    /// `(1.5 + 2.5 I)^0.5`.
    #[divan::bench]
    fn complex(b: Bencher) {
        power(b, z("1.5", "2.5"), n("0.5"));
    }

    /// `2.^100000.`, beyond the `f64` range.
    #[divan::bench]
    fn beyond_range(b: Bencher) {
        power(b, n("2."), n("100000."));
    }
}
