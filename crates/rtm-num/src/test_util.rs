// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Random-value generators shared by the tests of every number type.

use dashu_int::IBig;
use proptest::prelude::*;

use crate::{Integer, Number, Rational};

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

/// Numbers of every type, through the normalizing constructors.
pub(crate) fn any_number() -> impl Strategy<Value = Number> {
    prop_oneof![
        any_integer().prop_map(Number::from),
        any_rational().prop_map(Number::from),
    ]
}
