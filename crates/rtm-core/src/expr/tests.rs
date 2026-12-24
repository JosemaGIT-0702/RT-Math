// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashSet;

use proptest::prelude::*;

use super::*;
use crate::system;
use crate::test_util::{any_expr, f, num, sym};

#[test]
fn atoms_expose_their_contents() {
    let x = sym("x");
    assert_eq!(x.as_symbol(), SymbolId::lookup("ExprTest`x"));
    assert!(x.is_atom() && x.head().is_none() && x.args().is_empty());
    assert!(matches!(x.kind(), ExprKind::Symbol(_)));

    let n = Expr::from(-7);
    assert_eq!(n.as_number(), Some(&Number::from(Integer::from(-7))));
    assert!(n.is_atom() && n.as_symbol().is_none() && n.as_str().is_none());

    let s = Expr::string("x y");
    assert_eq!(s.as_str(), Some("x y"));
    assert!(matches!(s.kind(), ExprKind::String("x y")));
}

#[test]
fn normal_expressions_expose_head_and_args() {
    let (x, y) = (sym("x"), sym("y"));
    let e = Expr::normal(system::Plus, [x.clone(), Expr::from(2), y.clone()]);
    assert!(!e.is_atom());
    assert!(e.has_head(system::Plus) && !e.has_head(system::Times));
    assert!(e.head().unwrap().is_symbol(system::Plus));
    assert_eq!(e.args(), &[x.clone(), Expr::from(2), y][..]);
    match e.kind() {
        ExprKind::Normal { head, args } => {
            assert!(head.is_symbol(system::Plus));
            assert_eq!(args.len(), 3);
        }
        _ => panic!("not normal"),
    }
    // No arguments, and a head that is not a symbol: f[x][].
    let fx = f(&sym("f"), &[x]);
    let call = Expr::normal(fx.clone(), []);
    assert_eq!(call.head(), Some(&fx));
    assert!(call.args().is_empty() && !call.has_head(system::Plus));
}

#[test]
fn rationals_with_denominator_one_become_integers() {
    let half = Rational::new(Integer::from(2), Integer::from(4)).unwrap();
    assert_eq!(Expr::from(half), num("1/2"));
    let two = Rational::new(Integer::from(4), Integer::from(2)).unwrap();
    assert_eq!(Expr::from(two), Expr::from(2));
}

#[test]
fn equality_is_structural_identity() {
    // Same value, different kinds: SameQ says False.
    assert_ne!(Expr::from(1), num("1."));
    assert_ne!(num("1."), num("1.`30"));
    assert_ne!(sym("x"), Expr::string("x"));
    let x_global = Expr::symbol(SymbolId::intern("Global`x").unwrap());
    assert_ne!(sym("x"), x_global);
    // Argument order matters: sorting Orderless arguments is the evaluator's job.
    let (x, y) = (sym("x"), sym("y"));
    let plus = Expr::symbol(system::Plus);
    assert_ne!(
        f(&plus, &[x.clone(), y.clone()]),
        f(&plus, &[y.clone(), x.clone()])
    );
    // f[x] versus f[x][], and f[] versus f.
    let fx = f(&sym("f"), std::slice::from_ref(&x));
    assert_ne!(fx, Expr::normal(fx.clone(), []));
    assert_ne!(Expr::normal(sym("f"), []), sym("f"));
    // Built separately, equal.
    assert_eq!(fx, f(&sym("f"), &[sym("x")]));
    assert_eq!(
        fx.structural_hash(),
        f(&sym("f"), &[sym("x")]).structural_hash()
    );
}

#[test]
fn symbols_hash_by_name_not_by_id() {
    for name in ["System`Plus", "ExprTest`x"] {
        let id = SymbolId::intern(name).unwrap();
        assert_eq!(
            Expr::symbol(id).structural_hash(),
            StableHasher::of(Tag::Symbol, name)
        );
    }
}

#[test]
fn debug_prints_full_form() {
    let e = Expr::normal(
        system::Plus,
        [
            sym("x"),
            Expr::normal(system::Times, [num("-1/2"), sym("y")]),
            Expr::string("a \"b\""),
            num("1.5"),
            Expr::normal(Expr::normal(sym("f"), [Expr::from(1)]), []),
        ],
    );
    assert_eq!(
        format!("{e:?}"),
        r#"Plus[x, Times[-1/2, y], "a \"b\"", 1.5, f[1][]]"#
    );
}

#[test]
fn deep_expressions_do_not_overflow_the_stack() {
    const DEPTH: usize = 1_000_000;
    let head = sym("f");
    let build = || {
        let mut e = Expr::from(0);
        for _ in 0..DEPTH {
            e = Expr::normal(head.clone(), [e]);
        }
        e
    };
    let (a, b) = (build(), build());
    assert!(!Expr::ptr_eq(&a, &b));
    assert_eq!(a, b);
    let c = Expr::normal(head.clone(), [Expr::normal(head.clone(), [build()])]);
    assert_ne!(a, c);
    assert_eq!(format!("{a:?}").len(), DEPTH * 3 + 1);
    drop((a, b, c));
}

#[test]
fn shared_subtrees_survive_dropping_their_parent() {
    let shared = f(&sym("g"), &[sym("x"), Expr::from(1)]);
    let parent = f(&sym("f"), &[shared.clone(), shared.clone()]);
    drop(parent);
    assert_eq!(format!("{shared:?}"), "g[x, 1]");
}

#[test]
fn expressions_are_small_and_thread_safe() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Expr>();
    assert_eq!(size_of::<Expr>(), 8);
    assert_eq!(size_of::<Option<Expr>>(), 8);
}

#[test]
fn distinct_expressions_get_distinct_hashes() {
    // 100k small, similar expressions: f[i, j], g[i][j], and a few atoms.
    let (fs, g) = (sym("f"), sym("g"));
    let mut hashes = HashSet::new();
    let mut count = 0;
    for i in 0..300 {
        for j in 0..160 {
            let (i, j) = (Expr::from(i), Expr::from(j));
            hashes.insert(f(&fs, &[i.clone(), j.clone()]).structural_hash());
            hashes.insert(Expr::normal(f(&g, &[i]), [j]).structural_hash());
            count += 2;
        }
    }
    for i in 0..2000 {
        hashes.insert(Expr::from(i).structural_hash());
        hashes.insert(Expr::string(i.to_string()).structural_hash());
        hashes.insert(sym(&format!("s{i}")).structural_hash());
        count += 3;
    }
    assert_eq!(hashes.len(), count);
}

proptest! {
    #[test]
    fn equality_does_not_depend_on_hashes(a in any_expr(), b in any_expr()) {
        let same_text = format!("{a:?}") == format!("{b:?}");
        prop_assert_eq!(a.without_hashes() == b.without_hashes(), same_text);
    }

    #[test]
    fn equality_agrees_with_full_form_and_hash(a in any_expr(), b in any_expr()) {
        // FullForm text is an independent description of the structure,
        // since every leaf above prints differently.
        let same_text = format!("{a:?}") == format!("{b:?}");
        prop_assert_eq!(a == b, same_text);
        if a == b {
            prop_assert_eq!(a.structural_hash(), b.structural_hash());
        }
        prop_assert_eq!(a.clone(), a.clone());
    }

    #[test]
    fn rebuilding_gives_an_equal_expression(e in any_expr()) {
        fn rebuild(e: &Expr) -> Expr {
            match e.kind() {
                ExprKind::Symbol(id) => Expr::symbol(id),
                ExprKind::Number(n) => Expr::number(n.clone()),
                ExprKind::String(s) => Expr::string(s),
                ExprKind::Association(a) => Expr::association(a.rules().iter().map(rebuild)).unwrap(),
                ExprKind::Normal { head, args } => Expr::normal(rebuild(head), args.iter().map(rebuild)),
            }
        }
        let copy = rebuild(&e);
        prop_assert!(!Expr::ptr_eq(&e, &copy) || e.is_atom());
        prop_assert_eq!(copy.structural_hash(), e.structural_hash());
        prop_assert_eq!(copy, e);
    }

    #[test]
    fn hash_sets_find_equal_expressions(es in prop::collection::vec(any_expr(), 0..40)) {
        let set: HashSet<Expr> = es.iter().cloned().collect();
        let texts: HashSet<String> = es.iter().map(|e| format!("{e:?}")).collect();
        prop_assert_eq!(set.len(), texts.len());
        for e in &es {
            prop_assert!(set.contains(e));
        }
    }
}

// --- Pattern flag ---

/// Random expressions that sometimes contain pattern heads.
fn any_pattern_expr() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![
        3 => any_expr(),
        1 => prop::sample::select(vec![
            system::Blank,
            system::BlankSequence,
            system::Pattern,
            system::Alternatives,
            system::Condition,
            system::HoldPattern,
            system::List,
        ])
        .prop_map(Expr::symbol),
    ];
    leaf.prop_recursive(4, 48, 4, |inner| {
        (inner.clone(), prop::collection::vec(inner, 0..4))
            .prop_map(|(head, args)| Expr::normal(head, args))
    })
}

/// The flag's definition, checked by walking the whole tree.
fn has_pattern_head(e: &Expr) -> bool {
    match e.kind() {
        ExprKind::Normal { head, args } => {
            is_pattern_head(head) || has_pattern_head(head) || args.iter().any(has_pattern_head)
        }
        _ => false,
    }
}

#[test]
fn pattern_constructs_are_known() {
    let (x, y) = (sym("x"), sym("y"));
    let blank = Expr::normal(system::Blank, []);
    let x_ = Expr::normal(system::Pattern, [x.clone(), blank.clone()]);
    assert_eq!(blank.pattern_construct(), Some(system::Blank));
    assert_eq!(x_.pattern_construct(), Some(system::Pattern));
    // Containing one is not being one; nor is having one as head.
    let g = f(&sym("g"), std::slice::from_ref(&x_));
    assert_eq!(g.pattern_construct(), None);
    assert!(g.contains_pattern());
    assert_eq!(
        Expr::normal(blank.clone(), [x.clone()]).pattern_construct(),
        None
    );
    for e in [
        x,
        Expr::from(1),
        Expr::symbol(system::Blank),
        f(&sym("f"), &[y]),
    ] {
        assert_eq!(e.pattern_construct(), None, "{e:?}");
    }
    // The flag is structural: equal expressions agree.
    let again = Expr::normal(system::Pattern, [sym("x"), Expr::normal(system::Blank, [])]);
    assert_eq!(again, x_);
    assert_eq!(again.structural_hash(), x_.structural_hash());
}

#[test]
fn patterns_are_flagged() {
    let (x, y) = (sym("x"), sym("y"));
    let blank = Expr::normal(system::Blank, []);
    // x_ is Pattern[x, Blank[]]; f[x_] contains it.
    let x_ = Expr::normal(system::Pattern, [x.clone(), blank.clone()]);
    assert!(blank.contains_pattern() && x_.contains_pattern());
    assert!(f(&sym("f"), &[y.clone(), x_.clone()]).contains_pattern());
    // a | b matches more than itself, so it counts.
    assert!(Expr::normal(system::Alternatives, [x.clone(), y.clone()]).contains_pattern());
    // In a head: _[x].
    assert!(Expr::normal(blank, [x.clone()]).contains_pattern());
    // Verbatim[x] and HoldPattern[x] match x, not themselves.
    for head in [system::Verbatim, system::HoldPattern, system::Except] {
        assert!(Expr::normal(head, [x.clone()]).contains_pattern());
    }
    // No pattern: atoms, f[x, y], and the bare symbol Blank.
    for e in [
        x.clone(),
        Expr::from(1),
        Expr::string("x_"),
        f(&sym("f"), &[x, y]),
    ] {
        assert!(!e.contains_pattern(), "{e:?}");
    }
    assert!(!Expr::symbol(system::Blank).contains_pattern());
    // Deep inside.
    let mut deep = x_;
    for _ in 0..1000 {
        deep = f(&sym("g"), &[Expr::from(1), deep]);
    }
    assert!(deep.contains_pattern());
}

#[test]
fn nodes_stay_at_48_bytes() {
    assert_eq!(size_of::<Node>(), 48);
}

// --- Evaluation stamps ---

#[test]
fn stamps_are_never_reused() {
    let stamps: HashSet<EvalStamp> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| (0..1000).map(|_| EvalStamp::fresh()).collect::<Vec<_>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    assert_eq!(stamps.len(), 8000);
}

#[test]
fn marking_evaluated_is_per_stamp_and_per_node() {
    let (s1, s2) = (EvalStamp::fresh(), EvalStamp::fresh());
    let e = f(&sym("f"), &[sym("x")]);
    assert!(!e.is_evaluated(s1));
    e.mark_evaluated(s1);
    assert!(e.is_evaluated(s1) && !e.is_evaluated(s2));
    // Clones share the node, and so the stamp.
    let clone = e.clone();
    assert!(clone.is_evaluated(s1));
    // An equal expression built separately is another node: not marked.
    let rebuilt = f(&sym("f"), &[sym("x")]);
    assert!(rebuilt == e && !rebuilt.is_evaluated(s1));
    // A newer stamp replaces the old one (new definitions, or another session).
    e.mark_evaluated(s2);
    assert!(e.is_evaluated(s2) && !e.is_evaluated(s1) && !clone.is_evaluated(s1));
    // Any stamp replaces any other, older or newer: sessions take turns.
    e.mark_evaluated(s1);
    assert!(e.is_evaluated(s1) && !e.is_evaluated(s2));
    e.mark_evaluated(s2);
    // Subexpressions are separate nodes.
    assert!(!e.args()[0].is_evaluated(s2) && !e.head().unwrap().is_evaluated(s2));
    // Atoms carry no stamp.
    let x = sym("x");
    x.mark_evaluated(s1);
    assert!(!x.is_evaluated(s1));
}

proptest! {
    #[test]
    fn pattern_flag_matches_its_definition(e in any_pattern_expr()) {
        prop_assert_eq!(e.contains_pattern(), has_pattern_head(&e));
    }

    #[test]
    fn stamps_do_not_change_value_hash_or_order(a in any_expr(), b in any_expr()) {
        let (eq, hash, order) = (a == b, a.structural_hash(), a.cmp(&b));
        a.mark_evaluated(EvalStamp::fresh());
        prop_assert_eq!(a == b, eq);
        prop_assert_eq!(a.structural_hash(), hash);
        prop_assert_eq!(a.cmp(&b), order);
    }
}

#[test]
fn ref_count_counts_clones_not_equal_nodes() {
    let e = f(&sym("g"), &[sym("x")]);
    assert_eq!(e.ref_count(), 1);
    let copy = e.clone();
    assert_eq!(e.ref_count(), 2);
    let inside = f(&sym("h"), std::slice::from_ref(&e));
    assert_eq!(e.ref_count(), 3);
    let apart = f(&sym("g"), &[sym("x")]);
    assert_eq!((e.ref_count(), apart.ref_count()), (3, 1));
    drop((copy, inside));
    assert_eq!(e.ref_count(), 1);
}
