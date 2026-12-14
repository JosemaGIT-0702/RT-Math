// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::*;
use crate::test_util::{any_expr, f, num, sym};
use crate::{ExprKind, SymbolId, system};

/// The canonical order written as plainly as possible, straight from the
/// spec, as a reference for the loop-based implementation.
fn reference(a: &Expr, b: &Expr) -> Ordering {
    let rank = |e: &Expr| match e.kind() {
        ExprKind::Number(_) => 0,
        ExprKind::String(_) => 1,
        ExprKind::Symbol(_) => 2,
        ExprKind::Normal { .. } | ExprKind::Association(_) => 3,
    };
    // An association orders as `Association[rule, ...]`, after it.
    let normal = |e: &Expr| e.as_association().map(|a| a.to_normal());
    if normal(a).is_some() || normal(b).is_some() {
        let (x, y) = (
            normal(a).unwrap_or(a.clone()),
            normal(b).unwrap_or(b.clone()),
        );
        return reference(&x, &y).then(normal(a).is_some().cmp(&normal(b).is_some()));
    }
    match (a.kind(), b.kind()) {
        (ExprKind::Number(x), ExprKind::Number(y)) => x.cmp(y),
        (ExprKind::String(x), ExprKind::String(y)) => x.as_bytes().cmp(y.as_bytes()),
        (ExprKind::Symbol(x), ExprKind::Symbol(y)) => {
            let (x, y) = (x.name(), y.name());
            (x.short(), x.context()).cmp(&(y.short(), y.context()))
        }
        (ExprKind::Normal { head: h1, args: a1 }, ExprKind::Normal { head: h2, args: a2 }) => {
            reference(h1, h2).then_with(|| {
                for (x, y) in a1.iter().zip(a2) {
                    let o = reference(x, y);
                    if o != Ordering::Equal {
                        return o;
                    }
                }
                a1.len().cmp(&a2.len())
            })
        }
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Checks that `items` are in strictly increasing canonical order.
fn assert_increasing(items: &[Expr]) {
    for (i, a) in items.iter().enumerate() {
        for (j, b) in items.iter().enumerate() {
            assert_eq!(a.cmp(b), i.cmp(&j), "{a:?} vs {b:?}");
        }
    }
}

#[test]
fn the_rfc_example_is_in_order() {
    // 3 + "s" + a + f[a] + f[a, b] + f[b] + g[a]
    let (a, b) = (sym("a"), sym("b"));
    assert_increasing(&[
        Expr::from(3),
        Expr::string("s"),
        a.clone(),
        f(&sym("f"), std::slice::from_ref(&a)),
        f(&sym("f"), &[a.clone(), b.clone()]),
        f(&sym("f"), &[b]),
        f(&sym("g"), &[a]),
    ]);
}

#[test]
fn numbers_order_by_value_then_exact_machine_big() {
    assert_increasing(&[
        Expr::from(-2),
        num("-1/3"),
        Expr::from(0),
        num("0."),
        num("1/2"),
        num("0.5"),
        num("0.5`20"),
        num("0.5`40"),
        Expr::from(1),
        num("1."),
        num("1.`30"),
        num("100000000000000000000000000000"),
    ]);
}

#[test]
fn strings_order_by_bytes() {
    let strings = ["", "A", "B", "a", "ab", "b", "é", "α"];
    assert_increasing(&strings.map(Expr::string));
}

#[test]
fn symbols_order_by_short_name_then_context() {
    let s = |name: &str| Expr::symbol(SymbolId::intern(name).unwrap());
    assert_increasing(&[
        s("System`Pi"),
        s("ExprTest`a"),
        s("Global`a"),
        s("ExprTest`b"),
        s("ExprTest`x"),
    ]);
}

#[test]
fn symbols_order_by_name_not_creation_order() {
    // Created in reverse alphabetical order, so ids run the other way.
    let names: Vec<String> = (0..50).rev().map(|i| format!("Created`s{i:02}")).collect();
    let mut symbols: Vec<Expr> = names
        .iter()
        .map(|n| Expr::symbol(SymbolId::intern(n).unwrap()))
        .collect();
    symbols.sort();
    let sorted: Vec<String> = symbols
        .iter()
        .map(|e| e.as_symbol().unwrap().name().short().to_owned())
        .collect();
    let expected: Vec<String> = (0..50).map(|i| format!("s{i:02}")).collect();
    assert_eq!(sorted, expected);
}

#[test]
fn normal_expressions_order_by_head_then_arguments() {
    let (x, y) = (sym("x"), sym("y"));
    let (fs, g) = (sym("f"), sym("g"));
    assert_increasing(&[
        // f[] < f[x] < f[x, x] < f[x, y] < f[y]: arguments, prefix first.
        f(&fs, &[]),
        f(&fs, std::slice::from_ref(&x)),
        f(&fs, &[x.clone(), x.clone()]),
        f(&fs, &[x.clone(), y.clone()]),
        f(&fs, std::slice::from_ref(&y)),
        // The head decides before any argument: g[] > f[y].
        f(&g, &[]),
        f(&g, std::slice::from_ref(&x)),
        // A normal head comes after any symbol head: f[x][] > g[x].
        f(&f(&fs, std::slice::from_ref(&x)), &[]),
        f(&f(&fs, std::slice::from_ref(&x)), &[x]),
    ]);
}

#[test]
fn sorting_plus_arguments_is_deterministic() {
    let (x, y) = (sym("x"), sym("y"));
    let times = |c: i64, v: &Expr| Expr::normal(system::Times, [Expr::from(c), v.clone()]);
    let power = |v: &Expr, n: i64| Expr::normal(system::Power, [v.clone(), Expr::from(n)]);
    let mut terms = vec![
        power(&x, 2),
        times(3, &y),
        Expr::from(1),
        x.clone(),
        times(2, &x),
        y.clone(),
    ];
    terms.sort();
    let sorted = Expr::normal(system::Plus, terms);
    // Power < Times by name, and Times[2, x] < Times[3, y] by first argument.
    assert_eq!(
        format!("{sorted:?}"),
        "Plus[1, x, y, Power[x, 2], Times[2, x], Times[3, y]]"
    );
}

#[test]
fn deep_expressions_do_not_overflow_the_stack() {
    const DEPTH: usize = 1_000_000;
    let head = sym("f");
    let build = |leaf: i64| {
        let mut e = Expr::from(leaf);
        for _ in 0..DEPTH {
            e = Expr::normal(head.clone(), [e]);
        }
        e
    };
    let (a, b, c) = (build(0), build(0), build(1));
    assert_eq!(a.cmp(&b), Ordering::Equal);
    assert_eq!(a.cmp(&c), Ordering::Less);
    assert_eq!(c.cmp(&a), Ordering::Greater);
}

proptest! {
    #[test]
    fn order_matches_the_reference(a in any_expr(), b in any_expr()) {
        prop_assert_eq!(a.cmp(&b), reference(&a, &b));
    }

    #[test]
    fn order_agrees_with_equality(a in any_expr(), b in any_expr()) {
        prop_assert_eq!(a.cmp(&b) == Ordering::Equal, a == b);
        prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
        prop_assert_eq!(a.cmp(&a.clone()), Ordering::Equal);
    }

    #[test]
    fn order_ignores_hashes(a in any_expr(), b in any_expr()) {
        prop_assert_eq!(a.without_hashes().cmp(&b.without_hashes()), a.cmp(&b));
    }

    #[test]
    fn order_is_transitive(mut es in prop::collection::vec(any_expr(), 3..12)) {
        es.sort();
        for i in 0..es.len() {
            for j in i..es.len() {
                prop_assert!(es[i] <= es[j], "{:?} > {:?}", es[i], es[j]);
            }
        }
    }

    #[test]
    fn sorting_does_not_depend_on_input_order(
        es in prop::collection::vec(any_expr(), 0..12),
        seed in any::<u64>(),
    ) {
        let mut shuffled = es.clone();
        // A deterministic shuffle from the seed.
        let mut state = seed | 1;
        for i in (1..shuffled.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            shuffled.swap(i, (state % (i as u64 + 1)) as usize);
        }
        let mut sorted = es;
        sorted.sort();
        shuffled.sort();
        prop_assert_eq!(sorted, shuffled);
    }
}

/// `f[f[...f[e]...]]` with `depth` levels.
fn nest(e: &Expr, depth: usize) -> Expr {
    let head = sym("f");
    (0..depth).fold(e.clone(), |e, _| Expr::normal(head.clone(), [e]))
}

#[test]
fn symbols_agreeing_in_their_first_8_bytes_still_order_by_name() {
    let s = |name: &str| Expr::symbol(SymbolId::intern(name).unwrap());
    assert_increasing(&[
        s("KeyTest`abcdefg"),
        s("KeyTest`abcdefgh"),
        // Equal short names: the shorter context is a prefix, so it comes first.
        s("KeyTest`abcdefghi"),
        s("KeyTest`A`abcdefghi"),
        s("KeyTest`B`abcdefghi"),
        s("KeyTest`abcdefghj"),
        s("KeyTest`coefficientTerm17"),
        s("KeyTest`coefficientTerm18"),
        s("KeyTest`αβγδ"),
        s("KeyTest`αβγδε"),
    ]);
}

proptest! {
    #[test]
    fn symbol_order_matches_the_reference_for_long_names(
        a in "[a-c]{6,10}",
        b in "[a-c]{6,10}",
        ca in prop::sample::select(vec!["KeyProp`", "KeyProp`Z`"]),
        cb in prop::sample::select(vec!["KeyProp`", "KeyProp`Z`"]),
    ) {
        let x = Expr::symbol(SymbolId::intern(&format!("{ca}{a}")).unwrap());
        let y = Expr::symbol(SymbolId::intern(&format!("{cb}{b}")).unwrap());
        prop_assert_eq!(x.cmp(&y), reference(&x, &y));
        prop_assert_eq!(x.as_symbol().unwrap().cmp_by_name(y.as_symbol().unwrap()), reference(&x, &y));
    }

    #[test]
    fn nesting_across_the_recursion_limit_keeps_results(
        a in any_expr(),
        b in any_expr(),
        depth in prop::sample::select(vec![0, 1, 62, 63, 64, 65, 66, 100, 200]),
    ) {
        let (x, y) = (nest(&a, depth), nest(&b, depth));
        prop_assert_eq!(x.cmp(&y), a.cmp(&b));
        prop_assert_eq!(x == y, a == b);
        // With hashes zeroed, == has to walk all the way down too.
        prop_assert_eq!(x.without_hashes() == y.without_hashes(), a == b);
        prop_assert_eq!(x.without_hashes().cmp(&y.without_hashes()), a.cmp(&b));
    }
}

#[test]
fn the_documented_difference_from_mathematica_holds() {
    // Crate docs: we store 2 + A + B + E + Pi + a + b + x, where
    // Mathematica has 2 + a + A + b + B + E + Pi + x (checked 2026-12-09).
    let s = |name: &str| Expr::symbol(SymbolId::intern(name).unwrap());
    let mut terms = vec![
        s("Global`b"),
        s("Global`a"),
        s("Global`B"),
        s("Global`A"),
        Expr::symbol(system::Pi),
        s("Global`x"),
        Expr::from(2),
        Expr::symbol(system::E),
    ];
    terms.sort();
    let sum = Expr::normal(system::Plus, terms);
    assert_eq!(format!("{sum:?}"), "Plus[2, A, B, E, Pi, a, b, x]");
}
