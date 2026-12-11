// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Random-value generators shared by the tests of every number type.

use dashu_int::IBig;
use proptest::prelude::*;

use core::num::NonZeroU32;

use crate::{Integer, Number, Precision, Rational, Real};

/// Integers from every region that matters: small, around the i64
/// boundaries (where promotion happens) and big.
pub(crate) fn any_integer() -> impl Strategy<Value = Integer> {
    prop_oneof![
        any::<i64>().prop_map(Integer::from),
        (-100i64..100).prop_map(Integer::from),
        (-4i128..=4).prop_map(|d| Integer::from(i128::from(i64::MAX) + d)),
        (-4i128..=4).prop_map(|d| Integer::from(i128::from(i64::MIN) + d)),
        (any::<bool>(), prop::collection::vec(any::<u64>(), 1..5)).prop_map(|(neg, words)| {
            let m = words
                .iter()
                .fold(IBig::ZERO, |acc, w| (acc << 64) + IBig::from(*w));
            Integer::from_ibig(if neg { -m } else { m })
        }),
    ]
}

/// Rationals from every region that matters: small fractions (many common
/// factors and rounding ties), whole numbers, and fractions of any size.
pub(crate) fn any_rational() -> impl Strategy<Value = Rational> {
    prop_oneof![
        (-20i64..20, 1i64..20)
            .prop_map(|(n, d)| Rational::new(Integer::from(n), Integer::from(d)).unwrap()),
        any_integer().prop_map(Rational::from),
        (any_integer(), any_integer())
            .prop_filter_map("zero denominator", |(n, d)| Rational::new(n, d).ok()),
    ]
}

/// Exact numbers, through the normalizing constructors.
pub(crate) fn any_exact_number() -> impl Strategy<Value = Number> {
    prop_oneof![
        any_integer().prop_map(Number::from),
        any_rational().prop_map(Number::from),
    ]
}

/// Numbers of every type: exact numbers and reals.
pub(crate) fn any_number() -> impl Strategy<Value = Number> {
    prop_oneof![any_exact_number(), any_real().prop_map(Number::from)]
}

/// Complex numbers with parts of every type (some of them real numbers,
/// when the imaginary part is an exact 0).
pub(crate) fn any_complex() -> impl Strategy<Value = Number> {
    (any_number(), any_number()).prop_map(|(re, im)| Number::complex(re, im).expect("real parts"))
}

/// A big-real precision of `bits` bits.
pub(crate) fn bits(bits: u32) -> Precision {
    Precision::Bits(NonZeroU32::new(bits).expect("at least 1 bit"))
}

/// Normal `f64` values of both signs, over the whole exponent range.
pub(crate) fn any_normal_f64() -> impl Strategy<Value = f64> {
    use proptest::num::f64::{NEGATIVE, NORMAL, POSITIVE};
    NORMAL | POSITIVE | NEGATIVE
}

/// Reals from every region that matters: ordinary and extreme machine reals
/// (near the overflow and underflow limits), big reals of 2 to 300 bits, and
/// big reals far outside the f64 range.
pub(crate) fn any_real() -> impl Strategy<Value = Real> {
    let machine = |x: f64| Real::from_f64(x).expect("finite");
    prop_oneof![
        any_normal_f64().prop_map(machine),
        (-1000i32..1000).prop_map(move |n| machine(f64::from(n) / 8.0)),
        (1.0f64..2.0, -1022i32..-1000).prop_map(move |(m, e)| machine(m * 2f64.powi(e))),
        (1.0f64..2.0, 1000i32..1024).prop_map(move |(m, e)| machine(m * 2f64.powi(e))),
        (any_rational(), 2u32..300).prop_map(|(r, b)| Real::from_rational(&r, bits(b))),
        (any::<bool>(), any::<bool>(), 300u64..400, 2u32..120).prop_map(|(neg, tiny, k, b)| {
            let p = Integer::from(10).pow(k).unwrap();
            let x = if tiny {
                Rational::new(Integer::ONE, p).unwrap()
            } else {
                Rational::from(p)
            };
            Real::from_rational(&if neg { -x } else { x }, bits(b))
        }),
    ]
}
