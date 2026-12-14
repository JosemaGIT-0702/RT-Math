// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cases marked "Mathematica" were checked with Mathematica 15.0.1
//! (2026-12-14).

use core::cmp::Ordering;

use proptest::prelude::*;

use super::*;
use crate::test_util::{any_expr, f, num, sym};
use crate::{EvalStamp, ExprKind};

fn rule(key: &Expr, value: &Expr) -> Expr {
    Expr::normal(system::Rule, [key.clone(), value.clone()])
}

fn delayed(key: &Expr, value: &Expr) -> Expr {
    Expr::normal(system::RuleDelayed, [key.clone(), value.clone()])
}

fn assoc(rules: &[Expr]) -> Expr {
    Expr::association(rules.iter().cloned()).unwrap()
}

#[test]
fn an_association_is_an_atom_with_rules() {
    let (a, b) = (sym("a"), sym("b"));
    let e = assoc(&[rule(&a, &Expr::from(1)), delayed(&b, &sym("x"))]);
    assert!(e.is_atom() && e.head().is_none() && e.args().is_empty());
    let ExprKind::Association(view) = e.kind() else {
        panic!("{e:?}")
    };
    assert!(std::ptr::eq(view, e.as_association().unwrap()));
    assert_eq!(view.len(), 2);
    assert_eq!(
        view.rules(),
        [rule(&a, &Expr::from(1)), delayed(&b, &sym("x"))]
    );
    assert_eq!(view.get(&b), Some(&delayed(&b, &sym("x"))));
    assert_eq!(view.position(&a), Some(0));
    assert_eq!(view.get(&sym("c")), None);
    assert_eq!(
        format!("{e:?}"),
        "Association[Rule[a, 1], RuleDelayed[b, x]]"
    );
    assert_eq!(format!("{view:?}"), format!("{e:?}"));

    let empty = assoc(&[]);
    assert!(empty.as_association().unwrap().is_empty());
    assert_eq!(format!("{empty:?}"), "Association[]");
}

#[test]
fn a_repeated_key_takes_the_first_place_and_the_last_rule() {
    // Mathematica: <|a -> 1, b -> 2, a :> 3|> is <|a :> 3, b -> 2|>.
    let (a, b) = (sym("a"), sym("b"));
    let e = assoc(&[
        rule(&a, &Expr::from(1)),
        rule(&b, &Expr::from(2)),
        delayed(&a, &Expr::from(3)),
    ]);
    let expected = assoc(&[delayed(&a, &Expr::from(3)), rule(&b, &Expr::from(2))]);
    assert_eq!(e, expected);
}

#[test]
fn keys_compare_structurally() {
    // Mathematica: <|1 -> "i", 1. -> "r"|> keeps both keys.
    let e = assoc(&[
        rule(&num("1"), &Expr::string("i")),
        rule(&num("1."), &Expr::string("r")),
    ]);
    let view = e.as_association().unwrap();
    assert_eq!(view.len(), 2);
    assert_eq!(view.position(&num("1.")), Some(1));
    // A normal expression as a key, built separately.
    let key = || f(&sym("g"), &[sym("x"), Expr::from(1)]);
    let e = assoc(&[rule(&key(), &Expr::from(5))]);
    assert_eq!(e.as_association().unwrap().position(&key()), Some(0));
}

#[test]
fn only_rules_with_two_arguments_are_accepted() {
    let a = sym("a");
    let one = Expr::from(1);
    let not_rules = [
        one.clone(),
        Expr::normal(system::Rule, [a.clone()]),
        Expr::normal(system::Rule, [a.clone(), one.clone(), one.clone()]),
        f(&sym("g"), &[a.clone(), one.clone()]),
        Expr::normal(system::List, [rule(&a, &one)]),
    ];
    for bad in not_rules {
        let rules = [rule(&a, &one), bad.clone()];
        assert_eq!(
            Expr::association(rules),
            Err(NotARule { index: 1 }),
            "{bad:?}"
        );
    }
    assert_eq!(
        NotARule { index: 1 }.to_string(),
        "argument 2 of an association is not a rule"
    );
}

#[test]
fn it_hashes_and_orders_like_its_normal_expression() {
    let (a, b) = (sym("a"), sym("b"));
    let e = assoc(&[rule(&a, &Expr::from(1)), rule(&b, &Expr::from(2))]);
    let normal = e.as_association().unwrap().to_normal();
    assert!(normal.has_head(system::Association) && !normal.is_atom());
    assert_eq!(normal.structural_hash(), e.structural_hash());
    assert_ne!(normal, e);
    // Mathematica: SameQ[<|a -> 1, b -> 2|>, Association[a -> 1, b -> 2]]
    // is False, as normal and atom differ; the normal one sorts first.
    assert_eq!(normal.cmp(&e), Ordering::Less);
    assert_eq!(e.cmp(&normal), Ordering::Greater);
    // Mathematica: the rules' order matters for SameQ.
    let swapped = assoc(&[rule(&b, &Expr::from(2)), rule(&a, &Expr::from(1))]);
    assert_ne!(e, swapped);
    assert_eq!(e.cmp(&swapped), Ordering::Less);
    // Among other normal expressions, by head and rules.
    assert!(f(&sym("A"), &[]) < e && e < f(&sym("B"), &[]));
}

#[test]
fn flags_come_from_the_rules() {
    let pattern = Expr::normal(system::Blank, []);
    let e = assoc(&[rule(&sym("a"), &pattern)]);
    assert!(e.contains_pattern());
    assert!(!assoc(&[rule(&sym("a"), &Expr::from(1))]).contains_pattern());
}

#[test]
fn associations_carry_no_evaluation_stamp() {
    // Mathematica does not evaluate an association again once built.
    let e = assoc(&[rule(&sym("a"), &sym("x"))]);
    let stamp = EvalStamp::fresh();
    e.mark_evaluated(stamp);
    assert!(!e.is_evaluated(stamp));
}

#[test]
fn large_associations_use_their_index() {
    const N: i64 = 1000;
    // Every key twice: the second rule replaces the first in place.
    let rules = (0..2 * N).map(|i| rule(&Expr::from(i % N), &Expr::from(i)));
    let e = Expr::association(rules).unwrap();
    let view = e.as_association().unwrap();
    assert!(view.index.is_some());
    assert_eq!(view.len(), N as usize);
    for k in 0..N {
        assert_eq!(view.position(&Expr::from(k)), Some(k as usize));
        assert_eq!(
            view.get(&Expr::from(k)),
            Some(&rule(&Expr::from(k), &Expr::from(k + N)))
        );
    }
    assert_eq!(view.position(&Expr::from(N)), None);
    // The same expression without an index, as small associations are.
    let unindexed = e.without_hashes();
    assert!(unindexed.as_association().unwrap().index.is_none());
    assert_eq!(
        unindexed.as_association().unwrap().position(&Expr::from(7)),
        Some(7)
    );
}

#[test]
fn deep_associations_do_not_overflow_the_stack() {
    const DEPTH: usize = 200_000;
    let key = sym("k");
    let build = || {
        let mut e = Expr::from(0);
        for _ in 0..DEPTH {
            e = Expr::association([rule(&key, &e)]).unwrap();
        }
        e
    };
    let (a, b) = (build(), build());
    assert_eq!(a, b);
    assert_eq!(a.cmp(&b), Ordering::Equal);
    let normal = a.as_association().unwrap().to_normal();
    assert_eq!(normal.cmp(&a), Ordering::Less);
    drop((a, b, normal));
}

/// The reference: the last rule for each key, at the key's first place.
fn reference(rules: &[(Expr, Expr)]) -> Vec<Expr> {
    let mut out: Vec<Expr> = Vec::new();
    for (key, value) in rules {
        let new = rule(key, value);
        match out.iter().position(|r| r.args()[0] == *key) {
            Some(i) => out[i] = new,
            None => out.push(new),
        }
    }
    out
}

proptest! {
    #[test]
    fn lookups_agree_with_the_reference(
        rules in prop::collection::vec((any_expr(), any_expr()), 0..40),
        probe in any_expr(),
    ) {
        let e = Expr::association(rules.iter().map(|(k, v)| rule(k, v))).unwrap();
        let view = e.as_association().unwrap();
        let expected = reference(&rules);
        prop_assert_eq!(view.rules(), &expected[..]);
        for (i, r) in expected.iter().enumerate() {
            prop_assert_eq!(view.position(&r.args()[0]), Some(i));
        }
        let found = expected.iter().position(|r| r.args()[0] == probe);
        prop_assert_eq!(view.position(&probe), found);
    }
}
