// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::*;

fn any_attributes() -> impl Strategy<Value = Attributes> {
    prop::collection::vec(prop::sample::select(Attribute::ALL.to_vec()), 0..8)
        .prop_map(Attributes::from_iter)
}

#[test]
fn attributes_are_named_by_their_system_symbols() {
    for a in Attribute::ALL {
        let name = a.symbol().name();
        assert_eq!(name.as_str(), format!("System`{a:?}"));
        assert_eq!(Attribute::from_symbol(a.symbol()), Some(a));
    }
    assert_eq!(Attribute::from_symbol(system::Plus), None);
    assert_eq!(
        Attribute::from_symbol(SymbolId::intern("Global`Flat").unwrap()),
        None
    );
}

#[test]
fn all_is_alphabetical_and_every_bit_is_distinct() {
    let names: Vec<String> = Attribute::ALL.iter().map(|a| format!("{a:?}")).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted);
    let all: Attributes = Attribute::ALL.into_iter().collect();
    assert_eq!(all.len(), Attribute::ALL.len());
    assert!(Attribute::ALL.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn sets_list_in_alphabetical_order_like_mathematica() {
    // Mathematica: Attributes[Plus] and SetAttributes[f, {Temporary,
    // Orderless, Constant, Flat, HoldAll, ReadProtected}] (checked
    // 2026-12-09).
    use Attribute::*;
    let plus = Attributes::of(&[
        Protected,
        Orderless,
        OneIdentity,
        NumericFunction,
        Listable,
        Flat,
    ]);
    assert_eq!(
        format!("{plus:?}"),
        "{Flat, Listable, NumericFunction, OneIdentity, Orderless, Protected}"
    );
    let f: Attributes = [Temporary, Orderless, Constant, Flat, HoldAll, ReadProtected]
        .into_iter()
        .collect();
    assert_eq!(
        format!("{f:?}"),
        "{Constant, Flat, HoldAll, Orderless, ReadProtected, Temporary}"
    );
    assert_eq!(format!("{:?}", Attributes::EMPTY), "{}");
}

#[test]
fn insert_remove_and_contains() {
    let mut set = Attributes::default();
    assert!(set.is_empty() && set == Attributes::EMPTY);
    set.insert(Attribute::HoldAll);
    set.insert(Attribute::HoldAll);
    set.insert(Attribute::Listable);
    assert_eq!(set.len(), 2);
    assert!(set.contains(Attribute::HoldAll) && set.contains(Attribute::Listable));
    assert!(!set.contains(Attribute::HoldAllComplete) && !set.contains(Attribute::HoldFirst));
    set.remove(Attribute::HoldAll);
    set.remove(Attribute::Flat);
    assert_eq!(set, Attributes::from(Attribute::Listable));
}

proptest! {
    #[test]
    fn set_operations_match_membership(a in any_attributes(), b in any_attributes()) {
        for x in Attribute::ALL {
            prop_assert_eq!((a | b).contains(x), a.contains(x) || b.contains(x));
            prop_assert_eq!((a & b).contains(x), a.contains(x) && b.contains(x));
            prop_assert_eq!((a - b).contains(x), a.contains(x) && !b.contains(x));
        }
        prop_assert_eq!(a.iter().collect::<Attributes>(), a);
        prop_assert_eq!(a.iter().count(), a.len());
    }
}
