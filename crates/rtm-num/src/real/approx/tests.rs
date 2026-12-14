// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Error bounds against exact rational arithmetic: every upper bound is at
//! least the exact value, every lower bound at most, and both within a few
//! units in the last of their `BOUND_BITS` bits.

use dashu_ratio::RBig;
use proptest::prelude::*;

use super::*;

/// The exact value of `b`.
fn value(b: Bound) -> RBig {
    let m = RBig::from(b.m);
    let two = RBig::from(IBig::ONE << b.e.unsigned_abs() as usize);
    if b.e >= 0 { m * two } else { m / two }
}

/// The exact value of `x`.
fn mid_value(x: &Mid) -> RBig {
    let m = RBig::from(x.significand().clone());
    let two = RBig::from(IBig::ONE << x.exponent().unsigned_abs());
    if x.exponent() >= 0 { m * two } else { m / two }
}

/// `exact <= up <= exact (1 + 2^-(BOUND_BITS - 2))`.
fn is_upper(up: Bound, exact: &RBig) -> bool {
    let tolerance =
        RBig::ONE + RBig::from_parts(IBig::ONE, dashu_int::UBig::ONE << (BOUND_BITS - 2) as usize);
    value(up) >= *exact && value(up) <= exact * &tolerance
}

/// `exact (1 - 2^-(BOUND_BITS - 2)) <= down <= exact`.
fn is_lower(down: Bound, exact: &RBig) -> bool {
    let tolerance =
        RBig::ONE - RBig::from_parts(IBig::ONE, dashu_int::UBig::ONE << (BOUND_BITS - 2) as usize);
    value(down) <= *exact && value(down) >= exact * &tolerance
}

fn is_normal(b: Bound) -> bool {
    b.is_zero() || (b.m >> (BOUND_BITS - 1)) == 1 && b.m >> BOUND_BITS == 0
}

/// Bounds of every size from their `u128` constructor, sometimes 0.
fn bound() -> impl Strategy<Value = Bound> {
    prop_oneof![
        1 => Just(Bound::ZERO),
        9 => (1u128.., -300i64..300, any::<bool>()).prop_map(|(v, e, up)| Bound::new(v, e, false, up)),
    ]
}

fn mid() -> impl Strategy<Value = Mid> {
    (
        proptest::collection::vec(any::<u64>(), 1..6),
        any::<bool>(),
        -400isize..400,
    )
        .prop_map(|(words, negative, e)| {
            let m = words
                .iter()
                .fold(IBig::ZERO, |m, &w| (m << 64) + IBig::from(w));
            Mid::new(if negative { -m } else { m }, e)
        })
}

proptest! {
    #[test]
    fn construction_rounds_both_ways(
        v in prop_oneof![1u128..1 << 40, 1u128..],
        e in -300i64..300,
        lost: bool,
    ) {
        // With `lost`, the value is anywhere strictly between v and v + 1
        // units of 2^e.
        let unit = value(Bound::power_of_two(e.into()));
        let low = RBig::from(v) * &unit;
        let high = if lost { RBig::from(v + 1) * &unit } else { low.clone() };
        let (up, down) = (Bound::new(v, e, lost, true), Bound::new(v, e, lost, false));
        prop_assert!(is_normal(up) && is_normal(down));
        prop_assert!(is_upper(up, &high));
        prop_assert!(is_lower(down, &low));
    }

    #[test]
    fn midpoints_are_bounded(x in mid()) {
        let v = mid_value(&x);
        let exact = if v < RBig::ZERO { -v } else { v };
        prop_assert!(is_upper(Bound::up(&x), &exact));
        prop_assert!(is_lower(Bound::down(&x), &exact));
        prop_assert_eq!(mid_value(&Bound::power_of_two(lead(&x)).to_mid()) > exact, true);
    }

    #[test]
    fn operations_are_bounded(x in bound(), y in bound(), k in -100i64..100) {
        let (a, b) = (value(x), value(y));
        prop_assert!(is_upper(x.add_up(y), &(&a + &b)));
        prop_assert!(is_upper(x.mul_up(y), &(&a * &b)));
        prop_assert!(is_lower(x.mul_down(y), &(&a * &b)));
        prop_assert_eq!(value(x.scale(k)), &a * value(Bound::power_of_two(k.into())));
        prop_assert_eq!(x.cmp(y), a.cmp(&b));
        match x.div_up(y) {
            Some(q) => prop_assert!(is_upper(q, &(&a / &b))),
            None => prop_assert!(y.is_zero()),
        }
        if x.cmp(y) == Ordering::Greater {
            let d = &a - &b;
            let down = x.sub_down(y);
            prop_assert!(is_normal(down));
            prop_assert!(is_lower(down, &d));
        }
        let root = x.sqrt_down();
        prop_assert!(is_normal(root));
        prop_assert!(&value(root) * &value(root) <= a);
        let next = Bound { m: root.m + 1, ..root };
        prop_assert!(x.is_zero() || &value(next) * &value(next) > a);
    }
}
