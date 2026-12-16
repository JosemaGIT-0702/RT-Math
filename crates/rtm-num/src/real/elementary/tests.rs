// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::*;

/// The distance in ulps between two normal `f64`s of the same sign.
fn ulps(a: f64, b: f64) -> u64 {
    a.to_bits().abs_diff(b.to_bits())
}

/// The value of a result of the out-of-range way, which must lie in range
/// for these tests.
fn wide_exp(x: f64) -> f64 {
    let t = Float::from_repr(super::super::exact_f64(x), Context::new(WIDE));
    scaled_exp(t).unwrap().to_f64().unwrap()
}

proptest! {
    /// The range reduction agrees with `libm` where both apply.
    #[test]
    fn reduction_agrees_with_libm(x in -700.0..700.0f64) {
        prop_assert!(ulps(wide_exp(x), libm::exp(x)) <= 1, "{x}");
    }

    /// So does the way of powers beyond the range.
    #[test]
    fn wide_powers_agree_with_libm(x in 1e-10..1e10f64, y in -20.0..20.0f64) {
        let ctx = Context::<HalfEven>::new(WIDE);
        let log = ctx.ln(&super::super::exact_f64(x), None).unwrap().value();
        let t = ctx.mul(log.repr(), &super::super::exact_f64(y)).unwrap().value();
        let wide = scaled_exp(t).unwrap().to_f64().unwrap();
        prop_assert!(ulps(wide, libm::pow(x, y)) <= 1, "{x}^{y}");
    }
}

#[test]
fn powers_of_two_are_exact_beyond_the_range() {
    // 2^k for whole k is exact: e^(k log 2) with r = 0.
    let two = Real::from_f64(2.0).unwrap();
    for k in [1100.0, -1100.0, 1e6, -1e6] {
        let r = pow(&two, &Real::from_f64(k).unwrap()).unwrap();
        let back = r
            .checked_div(&pow(&two, &Real::from_f64(k - 1.0).unwrap()).unwrap())
            .unwrap();
        assert_eq!(back.to_f64(), Some(2.0), "2^{k}");
    }
}

#[test]
fn ln2_is_correct() {
    // log 2 to 55 digits (WIDE bits hold 57), from Mathematica's
    // N[Log[2], 55].
    let want = "0.6931471805599453094172321214581765680755001343602552541";
    let got = ln2()
        .clone()
        .with_base_and_precision::<10>(55)
        .value()
        .to_string();
    assert_eq!(got, want);
}
