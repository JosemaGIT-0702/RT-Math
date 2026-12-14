// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The enclosures against the exact values: with the exact-cost limit at 0
//! every power goes through Ziv's strategy first, and halfway cases (common
//! at a few bits of precision) must fall back to the exact value.

use proptest::prelude::*;

use super::*;
use crate::rational::Rational;
use crate::test_util::bits;

/// `m 2^e / q`.
fn exact(m: i64, e: i64, q: u32) -> Exact {
    let two = Rational::from(Integer::from(2).pow(e.unsigned_abs()).unwrap());
    let scale = if e < 0 { two.recip().unwrap() } else { two };
    let r = &(&Rational::from(Integer::from(m)) * &scale)
        * &Rational::new(Integer::ONE, Integer::from(q)).unwrap();
    // Dyadic values as big reals, the others as fractions.
    if q == 1 {
        Exact::real(&Real::from_rational(&r, bits(64)))
    } else {
        Exact::rational(&r)
    }
}

fn any_exact() -> impl Strategy<Value = Exact> {
    prop_oneof![
        (-40i64..40, -8i64..8, Just(1u32)),
        (any::<i32>().prop_map(i64::from), -300i64..300, Just(1u32)),
        (-40i64..40, -8i64..8, 1u32..12),
    ]
    .prop_map(|(m, e, q)| exact(m, e, q))
}

/// The exact `(a + b I)^n`, or its square root's, rounded once.
fn reference(
    a: &Exact,
    b: &Exact,
    n: i64,
    half: bool,
    precision: Precision,
) -> Option<(Real, Real)> {
    let (mut re, mut im) = (a.to_rational(), b.to_rational());
    if half {
        (re, im) = gaussian::sqrt(&re, &im)?;
    }
    let raw = gaussian::pow_raw(&re, &im, &Integer::from(n)).ok()?;
    let at = |v: &IBig| {
        with_precision(
            rounded(v.clone(), &raw.den, precision.bits()).unwrap(),
            precision,
        )
    };
    Some((at(&raw.re), at(&raw.im)))
}

proptest! {
    #[test]
    fn integer_powers_match_the_exact_value(a in any_exact(), b in any_exact(), n in -12i64..12, b_bits in 2u32..80) {
        prop_assume!(n != 0 && !(a.is_zero() && b.is_zero()));
        let p = bits(b_bits);
        let got = pow_with_limit(&a, &b, &Integer::from(n), p, 0).unwrap();
        prop_assert_eq!(Some(got), reference(&a, &b, n, false, p));
    }

    /// Squares of Gaussian dyadic numbers have exact square roots, whose
    /// powers are often representable or halfway at low precision.
    #[test]
    fn half_powers_of_squares_match_the_exact_value(x in 1i64..40, y in 1i64..40, y_neg in any::<bool>(), e in -6i64..6, k in -4i64..4, b_bits in 2u32..40) {
        let (y, p) = (if y_neg { -y } else { y }, 2 * k + 1);
        let (w_re, w_im) = (exact(x, e, 1).to_rational(), exact(y, e, 1).to_rational());
        let (re, im) = gaussian::pow(&w_re, &w_im, &Integer::from(2)).unwrap();
        let to_exact = |r: &Rational| Exact::real(&Real::from_rational(r, bits(200)));
        let (a, b) = (to_exact(&re), to_exact(&im));
        let precision = bits(b_bits);
        let got = half_pow_with_limit(&a, &b, &Integer::from(p), precision, 0).unwrap();
        prop_assert_eq!(Some(got), reference(&a, &b, p, true, precision));
    }
}
