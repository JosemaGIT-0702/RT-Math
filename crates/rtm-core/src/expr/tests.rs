// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashSet;

use proptest::prelude::*;

use super::*;
use crate::system;

fn sym(short: &str) -> Expr {
    Expr::symbol(SymbolId::intern(&format!("ExprTest`{short}")).unwrap())
}

/// A number from a literal, or a rational from `p/q`.
fn num(text: &str) -> Expr {
    match text.split_once('/') {
        Some((p, q)) => Expr::from(Rational::new(p.parse().unwrap(), q.parse().unwrap()).unwrap()),
        None => Expr::number(text.parse::<Number>().unwrap()),
    }
}

fn f(head: &Expr, args: &[Expr]) -> Expr {
    Expr::normal(head.clone(), args.iter().cloned())
}

/// Random expressions over a small set of leaves, so that equal
/// subexpressions built separately come up often.
fn any_expr() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![
        prop::sample::select(vec!["x", "y", "f", "g"]).prop_map(sym),
        (-3i64..3).prop_map(Expr::from),
        prop::sample::select(vec!["1/2", "-1/3", "1.", "0.5", "1.`30"]).prop_map(num),
        prop::sample::select(vec!["", "x", "a b"]).prop_map(Expr::string),
    ];
    leaf.prop_recursive(5, 64, 4, |inner| {
        (inner.clone(), prop::collection::vec(inner, 0..4))
            .prop_map(|(head, args)| Expr::normal(head, args))
    })
}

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

/// A copy of `e` where every normal node has hash 0, so `==` cannot use
/// hashes and has to compare structure.
fn without_hashes(e: &Expr) -> Expr {
    match e.kind() {
        ExprKind::Normal { head, args } => {
            let items = std::iter::once(head)
                .chain(args)
                .map(without_hashes)
                .collect();
            Expr(Arc::new(Node::Normal(Normal { items, hash: 0 })))
        }
        _ => e.clone(),
    }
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
        prop_assert_eq!(without_hashes(&a) == without_hashes(&b), same_text);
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
