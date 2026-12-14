// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of complex numbers, which are [`Number`]s.
//!
//! - Machine complex numbers next to the textbook formulas on two `f64`s.
//!   Ours use `fma`, Smith's division and an overflow-safe absolute value,
//!   and fall back to big reals when a part leaves the `f64` range.
//! - Exact (Gaussian rational) numbers next to the same work done by hand
//!   with [`Rational`]s.
//! - Big complex numbers next to the textbook formulas on the raw backend
//!   (`dashu-float`) at the same precision. Ours round each part correctly
//!   (Ziv's strategy, with an exact fallback), the backend's formulas round
//!   every intermediate step, so part of the cost buys correctness.

use std::hint::black_box;

use dashu_float::FBig;
use dashu_float::round::mode::HalfEven;
use divan::{AllocProfiler, Bencher};
use rtm_num::{Integer, Number, Precision, Rational, Real};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

type F = FBig<HalfEven, 2>;

/// Decimal digits of precision for the big benchmarks.
const DIGITS: [u32; 4] = [30, 300, 3000, 30_000];

fn q(a: i64, b: i64) -> Rational {
    Rational::new(Integer::from(a), Integer::from(b)).unwrap()
}

fn complex(re: impl Into<Number>, im: impl Into<Number>) -> Number {
    Number::complex(re.into(), im.into()).unwrap()
}

fn n(k: i64) -> Number {
    Number::from(Integer::from(k))
}

fn half() -> Number {
    Number::from(q(1, 2))
}

/// Complex numbers on two `f64`s with the textbook formulas.
mod textbook {
    #[derive(Clone, Copy)]
    pub struct C(pub f64, pub f64);

    impl C {
        pub fn add(self, w: C) -> C {
            C(self.0 + w.0, self.1 + w.1)
        }

        pub fn mul(self, w: C) -> C {
            C(self.0 * w.0 - self.1 * w.1, self.0 * w.1 + self.1 * w.0)
        }

        pub fn div(self, w: C) -> C {
            let d = w.0 * w.0 + w.1 * w.1;
            C(
                (self.0 * w.0 + self.1 * w.1) / d,
                (self.1 * w.0 - self.0 * w.1) / d,
            )
        }

        pub fn abs(self) -> f64 {
            (self.0 * self.0 + self.1 * self.1).sqrt()
        }

        pub fn sqrt(self) -> C {
            let r = ((self.abs() + self.0.abs()) / 2.0).sqrt();
            if self.0 >= 0.0 {
                C(r, self.1 / (2.0 * r))
            } else {
                C(self.1.abs() / (2.0 * r), r.copysign(self.1))
            }
        }

        pub fn pow(self, mut n: u32) -> C {
            let (mut base, mut acc) = (self, C(1.0, 0.0));
            while n > 0 {
                if n & 1 == 1 {
                    acc = acc.mul(base);
                }
                base = base.mul(base);
                n >>= 1;
            }
            acc
        }
    }
}

/// Machine complex numbers. The `f64` additions and products cost less
/// than divan's loop overhead, which it subtracts: they show as 0 ns.
mod machine {
    use super::textbook::C;
    use super::*;

    const Z: C = C(1.0 / 3.0, 22.0 / 7.0);
    const W: C = C(0.7, -1.3);

    fn ours() -> (Number, Number) {
        let real = |x: f64| Number::from(Real::from_f64(x).unwrap());
        (complex(real(Z.0), real(Z.1)), complex(real(W.0), real(W.1)))
    }

    #[divan::bench]
    fn add_f64() -> C {
        black_box(Z).add(black_box(W))
    }

    #[divan::bench]
    fn add_number(b: Bencher) {
        let (z, w) = ours();
        b.bench_local(|| black_box(&z).checked_add(black_box(&w)));
    }

    #[divan::bench]
    fn mul_f64() -> C {
        black_box(Z).mul(black_box(W))
    }

    #[divan::bench]
    fn mul_number(b: Bencher) {
        let (z, w) = ours();
        b.bench_local(|| black_box(&z).checked_mul(black_box(&w)));
    }

    #[divan::bench]
    fn div_f64() -> C {
        black_box(Z).div(black_box(W))
    }

    #[divan::bench]
    fn div_number(b: Bencher) {
        let (z, w) = ours();
        b.bench_local(|| black_box(&z).checked_div(black_box(&w)));
    }

    #[divan::bench]
    fn abs_f64() -> f64 {
        black_box(Z).abs()
    }

    #[divan::bench]
    fn abs_number(b: Bencher) {
        let (z, _) = ours();
        b.bench_local(|| black_box(&z).abs());
    }

    #[divan::bench]
    fn sqrt_f64() -> C {
        black_box(Z).sqrt()
    }

    #[divan::bench]
    fn sqrt_number(b: Bencher) {
        let (z, _) = ours();
        let half = half();
        b.bench_local(|| black_box(&z).pow(black_box(&half)));
    }

    #[divan::bench]
    fn pow_7_f64() -> C {
        black_box(Z).pow(black_box(7))
    }

    #[divan::bench]
    fn pow_7_number(b: Bencher) {
        let (z, _) = ours();
        let seven = n(7);
        b.bench_local(|| black_box(&z).pow(black_box(&seven)));
    }

    #[divan::bench]
    fn to_string_number(b: Bencher) {
        let (z, _) = ours();
        b.bench_local(|| black_box(&z).to_string());
    }
}

/// Gaussian rationals: `1/3 + 2/7 I` and `5/11 - 3/13 I`.
mod exact {
    use super::*;

    fn parts() -> [Rational; 4] {
        [q(1, 3), q(2, 7), q(5, 11), q(-3, 13)]
    }

    fn ours() -> (Number, Number) {
        let [a, b, c, d] = parts();
        (complex(a, b), complex(c, d))
    }

    #[divan::bench]
    fn add_rationals(b: Bencher) {
        let [x, y, u, v] = parts();
        b.bench_local(|| (black_box(&x) + black_box(&u), black_box(&y) + black_box(&v)));
    }

    #[divan::bench]
    fn add_number(b: Bencher) {
        let (z, w) = ours();
        b.bench_local(|| black_box(&z).checked_add(black_box(&w)));
    }

    #[divan::bench]
    fn mul_rationals(b: Bencher) {
        let [x, y, u, v] = parts();
        b.bench_local(|| {
            let (x, y, u, v) = (black_box(&x), black_box(&y), black_box(&u), black_box(&v));
            (&(x * u) - &(y * v), &(x * v) + &(y * u))
        });
    }

    #[divan::bench]
    fn mul_number(b: Bencher) {
        let (z, w) = ours();
        b.bench_local(|| black_box(&z).checked_mul(black_box(&w)));
    }

    #[divan::bench]
    fn div_rationals(b: Bencher) {
        let [x, y, u, v] = parts();
        b.bench_local(|| {
            let (x, y, u, v) = (black_box(&x), black_box(&y), black_box(&u), black_box(&v));
            let d = &(u * u) + &(v * v);
            (
                (&(x * u) + &(y * v)).checked_div(&d),
                (&(y * u) - &(x * v)).checked_div(&d),
            )
        });
    }

    #[divan::bench]
    fn div_number(b: Bencher) {
        let (z, w) = ours();
        b.bench_local(|| black_box(&z).checked_div(black_box(&w)));
    }

    /// `(1/3 + 2/7 I)^k`, exact.
    #[divan::bench(args = [10, 100, 1000])]
    fn pow_number(b: Bencher, k: i64) {
        let (z, _) = ours();
        let k = n(k);
        b.bench_local(|| black_box(&z).pow(black_box(&k)));
    }

    /// `(-5 + 12 I)^(1/2) = 2 + 3 I`, found exactly.
    #[divan::bench]
    fn sqrt_number(b: Bencher) {
        let z = complex(n(-5), n(12));
        let half = half();
        b.bench_local(|| black_box(&z).pow(black_box(&half)));
    }

    #[divan::bench]
    fn to_string_number(b: Bencher) {
        let (z, _) = ours();
        b.bench_local(|| black_box(&z).to_string());
    }
}

/// `1/3 + 22/7 I` and `5/11 - 3/13 I` at `digits` digits.
mod big {
    use super::*;

    fn ours(digits: u32) -> (Number, Number) {
        let p = Precision::from_digits(f64::from(digits)).unwrap();
        let r = |a, b| Number::from(Real::from_rational(&q(a, b), p));
        (complex(r(1, 3), r(22, 7)), complex(r(5, 11), r(-3, 13)))
    }

    fn theirs(digits: u32) -> ([F; 2], [F; 2]) {
        let bits = Precision::from_digits(f64::from(digits)).unwrap().bits() as usize;
        let r = |a: i32, b: i32| F::from(a).with_precision(bits).value() / F::from(b);
        ([r(1, 3), r(22, 7)], [r(5, 11), r(-3, 13)])
    }

    fn product([a, b]: &[F; 2], [c, d]: &[F; 2]) -> [F; 2] {
        [a * c - b * d, a * d + b * c]
    }

    #[divan::bench(args = DIGITS)]
    fn add_number(b: Bencher, digits: u32) {
        let (z, w) = ours(digits);
        b.bench_local(|| black_box(&z).checked_add(black_box(&w)));
    }

    #[divan::bench(args = DIGITS)]
    fn add_dashu(b: Bencher, digits: u32) {
        let ([x, y], [u, v]) = theirs(digits);
        b.bench_local(|| (black_box(&x) + black_box(&u), black_box(&y) + black_box(&v)));
    }

    #[divan::bench(args = DIGITS)]
    fn mul_number(b: Bencher, digits: u32) {
        let (z, w) = ours(digits);
        b.bench_local(|| black_box(&z).checked_mul(black_box(&w)));
    }

    #[divan::bench(args = DIGITS)]
    fn mul_dashu(b: Bencher, digits: u32) {
        let (z, w) = theirs(digits);
        b.bench_local(|| product(black_box(&z), black_box(&w)));
    }

    #[divan::bench(args = DIGITS)]
    fn div_number(b: Bencher, digits: u32) {
        let (z, w) = ours(digits);
        b.bench_local(|| black_box(&z).checked_div(black_box(&w)));
    }

    #[divan::bench(args = DIGITS)]
    fn div_dashu(b: Bencher, digits: u32) {
        let ([x, y], [u, v]) = theirs(digits);
        b.bench_local(|| {
            let (x, y, u, v) = (black_box(&x), black_box(&y), black_box(&u), black_box(&v));
            let d = u * u + v * v;
            ((x * u + y * v) / &d, (y * u - x * v) / &d)
        });
    }

    #[divan::bench(args = DIGITS)]
    fn abs_number(b: Bencher, digits: u32) {
        let (z, _) = ours(digits);
        b.bench_local(|| black_box(&z).abs());
    }

    #[divan::bench(args = DIGITS)]
    fn abs_dashu(b: Bencher, digits: u32) {
        let ([x, y], _) = theirs(digits);
        b.bench_local(|| {
            let (x, y) = (black_box(&x), black_box(&y));
            (x * x + y * y).sqrt()
        });
    }

    /// The principal square root, `z^(1/2)`.
    #[divan::bench(args = DIGITS)]
    fn sqrt_number(b: Bencher, digits: u32) {
        let (z, _) = ours(digits);
        let half = half();
        b.bench_local(|| black_box(&z).pow(black_box(&half)));
    }

    /// The textbook formula for `re > 0`: `r = sqrt((|z| + re)/2)`,
    /// `r + im/(2 r) I`.
    #[divan::bench(args = DIGITS)]
    fn sqrt_dashu(b: Bencher, digits: u32) {
        let ([x, y], _) = theirs(digits);
        b.bench_local(|| {
            let (x, y) = (black_box(&x), black_box(&y));
            let r = (((x * x + y * y).sqrt() + x) / F::from(2)).sqrt();
            let im = y / (F::from(2) * &r);
            (r, im)
        });
    }

    #[divan::bench(args = DIGITS)]
    fn pow_1000_number(b: Bencher, digits: u32) {
        let (z, _) = ours(digits);
        let k = n(1000);
        b.bench_local(|| black_box(&z).pow(black_box(&k)));
    }

    /// Repeated squaring, every step rounded.
    #[divan::bench(args = DIGITS)]
    fn pow_1000_dashu(b: Bencher, digits: u32) {
        let (z, _) = theirs(digits);
        b.bench_local(|| {
            let mut base = black_box(&z).clone();
            let mut acc: Option<[F; 2]> = None;
            let mut k = 1000u32;
            while k > 0 {
                if k & 1 == 1 {
                    acc = Some(match acc {
                        Some(a) => product(&a, &base),
                        None => base.clone(),
                    });
                }
                base = product(&base, &base);
                k >>= 1;
            }
            acc
        });
    }

    #[divan::bench(args = DIGITS)]
    fn to_string_number(b: Bencher, digits: u32) {
        let (z, _) = ours(digits);
        b.bench_local(|| black_box(&z).to_string());
    }
}
