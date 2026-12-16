// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::*;
use crate::test_util::{any_expr, f, num, sym};

fn times(args: &[Expr]) -> Expr {
    f(&Expr::symbol(system::Times), args)
}

fn plus(args: &[Expr]) -> Expr {
    f(&Expr::symbol(system::Plus), args)
}

fn power(b: Expr, n: Expr) -> Expr {
    f(&Expr::symbol(system::Power), &[b, n])
}

/// Each list in the order Mathematica 15's `Sort` gives (products and sums
/// written with their arguments in the canonical order, as the evaluator
/// stores them).
fn mathematica_sorted() -> Vec<Vec<Expr>> {
    let (a, b, c, x, y, z) = (sym("a"), sym("b"), sym("c"), sym("x"), sym("y"), sym("z"));
    let g = sym("g");
    let fx = |args: &[Expr]| f(&sym("f"), args);
    vec![
        // {a, x^(-1), Sqrt[x], x, 2*x, x^2, x^3, x^y, y, x*y, x^2*y, x*y^2,
        //  y^x, f[], f[a], f[b], f[a, b], g[a]}
        vec![
            a.clone(),
            power(x.clone(), num("-1")),
            power(x.clone(), num("1/2")),
            x.clone(),
            times(&[num("2"), x.clone()]),
            power(x.clone(), num("2")),
            power(x.clone(), num("3")),
            power(x.clone(), y.clone()),
            y.clone(),
            times(&[x.clone(), y.clone()]),
            times(&[power(x.clone(), num("2")), y.clone()]),
            times(&[x.clone(), power(y.clone(), num("2"))]),
            power(y.clone(), x.clone()),
            fx(&[]),
            fx(std::slice::from_ref(&a)),
            fx(std::slice::from_ref(&b)),
            fx(&[a.clone(), b.clone()]),
            f(&g, std::slice::from_ref(&a)),
        ],
        // {-1 + x, -x, x, x^2, 1 + x, 2 + x, -1 + x^2, 1 + x^2}
        vec![
            plus(&[num("-1"), x.clone()]),
            times(&[num("-1"), x.clone()]),
            x.clone(),
            power(x.clone(), num("2")),
            plus(&[num("1"), x.clone()]),
            plus(&[num("2"), x.clone()]),
            plus(&[num("-1"), power(x.clone(), num("2"))]),
            plus(&[num("1"), power(x.clone(), num("2"))]),
        ],
        // {2*a, 2 + a, a*b, a + b, 2*a + b, a + 2*b, b*c, a*b*c, b + c,
        //  a + b + c}
        vec![
            times(&[num("2"), a.clone()]),
            plus(&[num("2"), a.clone()]),
            times(&[a.clone(), b.clone()]),
            plus(&[a.clone(), b.clone()]),
            plus(&[times(&[num("2"), a.clone()]), b.clone()]),
            plus(&[a.clone(), times(&[num("2"), b.clone()])]),
            times(&[b.clone(), c.clone()]),
            times(&[a.clone(), b.clone(), c.clone()]),
            plus(&[b.clone(), c.clone()]),
            plus(&[a.clone(), b.clone(), c.clone()]),
        ],
        // {a^2, b^2, a + b, (a + b)^2, a*x, b*x, (a + b)*x, (a + c)*x}
        vec![
            power(a.clone(), num("2")),
            power(b.clone(), num("2")),
            plus(&[a.clone(), b.clone()]),
            power(plus(&[a.clone(), b.clone()]), num("2")),
            times(&[a.clone(), x.clone()]),
            times(&[b.clone(), x.clone()]),
            times(&[plus(&[a.clone(), b.clone()]), x.clone()]),
            times(&[plus(&[a.clone(), c.clone()]), x.clone()]),
        ],
        // {x, x/y^2, y^(-1), x/y, x^2/y, y, x*y, z}
        vec![
            x.clone(),
            times(&[x.clone(), power(y.clone(), num("-2"))]),
            power(y.clone(), num("-1")),
            times(&[x.clone(), power(y.clone(), num("-1"))]),
            times(&[power(x.clone(), num("2")), power(y.clone(), num("-1"))]),
            y.clone(),
            times(&[x.clone(), y.clone()]),
            z,
        ],
        // {-x, x/2, x, 1.5*x, (3*x)/2, 2*x}: 1.5 before 3/2 in
        // Mathematica; RT-Math puts exact numbers first.
        vec![
            times(&[num("-1"), x.clone()]),
            times(&[num("1/2"), x.clone()]),
            x.clone(),
            times(&[num("3/2"), x.clone()]),
            times(&[num("1.5"), x.clone()]),
            times(&[num("2"), x.clone()]),
        ],
        // {1.5, 2, 2^(1/3), Sqrt[2], 2^x, Sqrt[3], 3^x, E, Pi, x, x^2}
        vec![
            num("1.5"),
            num("2"),
            power(num("2"), num("1/3")),
            power(num("2"), num("1/2")),
            power(num("2"), x.clone()),
            power(num("3"), num("1/2")),
            power(num("3"), x.clone()),
            Expr::symbol(system::E),
            Expr::symbol(system::Pi),
            x.clone(),
            power(x.clone(), num("2")),
        ],
        // {"s", x, 2*x, "t"*x, x^2, f[x]}
        vec![
            Expr::string("s"),
            x.clone(),
            times(&[num("2"), x.clone()]),
            times(&[Expr::string("t"), x.clone()]),
            power(x.clone(), num("2")),
            fx(std::slice::from_ref(&x)),
        ],
        // Strings.
        [
            "", "_", " ", "1", "a", "A", "a1", "aa", "a-b", "a b", "ab", "aB", "Ab", "AB", "b",
            "ba",
        ]
        .into_iter()
        .map(Expr::string)
        .collect(),
        // Symbols.
        [
            "a", "A", "a1", "aa", "ab", "aB", "Ab", "a$b", "b", "B", "x1", "x10", "x2", "x$", "Z",
            "zz", "\u{3b1}", "$x",
        ]
        .into_iter()
        .map(sym)
        .collect(),
        // Normal expressions: {1[a], "x"[a], a[g], f[b], f[a, b], g[a], {b},
        // {a, b}, f[a][b]}
        vec![
            f(&num("1"), std::slice::from_ref(&a)),
            f(&Expr::string("x"), std::slice::from_ref(&a)),
            f(&a, std::slice::from_ref(&g)),
            fx(std::slice::from_ref(&b)),
            fx(&[a.clone(), b.clone()]),
            f(&g, std::slice::from_ref(&a)),
            f(&Expr::symbol(system::List), std::slice::from_ref(&b)),
            f(&Expr::symbol(system::List), &[a.clone(), b.clone()]),
            f(&fx(std::slice::from_ref(&a)), std::slice::from_ref(&b)),
        ],
    ]
}

#[test]
fn sorts_as_mathematica() {
    for list in mathematica_sorted() {
        for pair in list.windows(2) {
            assert_eq!(
                pair[0].user_cmp(&pair[1]),
                Less,
                "{:?} before {:?}",
                pair[0],
                pair[1]
            );
            assert_eq!(pair[1].user_cmp(&pair[0]), Greater);
        }
    }
}

/// Random sums, products and powers over a few leaves, with arguments in
/// the canonical order as the evaluator stores them.
fn algebraic() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![
        prop::sample::select(vec!["a", "b", "x", "X"]).prop_map(sym),
        (-2i64..3).prop_map(Expr::from),
        prop::sample::select(vec!["1/2", "1.5"]).prop_map(num),
        Just(Expr::string("s")),
    ];
    leaf.prop_recursive(4, 32, 3, |inner| {
        let sorted = |mut args: Vec<Expr>| {
            args.sort();
            args
        };
        prop_oneof![
            prop::collection::vec(inner.clone(), 2..4).prop_map(move |a| times(&sorted(a))),
            prop::collection::vec(inner.clone(), 2..4).prop_map(move |a| plus(&sorted(a))),
            (inner.clone(), inner.clone()).prop_map(|(b, n)| power(b, n)),
            (inner.clone(), inner).prop_map(|(h, x)| f(&sym("f"), &[h, x])),
        ]
    })
}

fn any() -> impl Strategy<Value = Expr> {
    prop_oneof![algebraic(), any_expr()]
}

proptest! {
    #[test]
    fn total_and_antisymmetric(a in any(), b in any()) {
        let order = a.user_cmp(&b);
        prop_assert_eq!(order, b.user_cmp(&a).reverse());
        prop_assert_eq!(order == Equal, a == b);
        prop_assert_eq!(a.user_cmp(&a), Equal);
    }

    #[test]
    fn transitive(a in algebraic(), b in algebraic(), c in algebraic()) {
        let mut v = [a, b, c];
        v.sort_by(Expr::user_cmp);
        prop_assert_ne!(v[0].user_cmp(&v[1]), Greater);
        prop_assert_ne!(v[1].user_cmp(&v[2]), Greater);
        prop_assert_ne!(v[0].user_cmp(&v[2]), Greater);
    }
}

#[test]
fn deep_expressions_compare() {
    let (mut a, mut b) = (sym("x"), sym("y"));
    for _ in 0..100_000 {
        a = power(a, num("2"));
        b = power(b, num("2"));
    }
    assert_eq!(a.user_cmp(&b), Less);
    // Dropped by a loop, as other tests do with very deep expressions.
    for e in [a, b] {
        let mut e = Some(e);
        while let Some(x) = e.take() {
            e = x.args().first().cloned();
        }
    }
}

/// A case proptest found: sums not flattened, inside sums.
#[test]
fn nested_sums_are_transitive() {
    let (a, b, x) = (sym("a"), sym("b"), sym("x"));
    let zero = num("0");
    let p = times(&[a.clone(), plus(&[a.clone(), x])]);
    let q = plus(&[plus(&[zero.clone(), a.clone()]), power(b, a.clone())]);
    let r = plus(&[zero.clone(), plus(&[zero.clone(), times(&[zero, a])])]);
    let mut v = [p, q, r];
    v.sort_by(Expr::user_cmp);
    assert_ne!(v[0].user_cmp(&v[2]), Greater);
}

/// Calls of `Power` without two arguments are calls like any other, not
/// powers: comparing them ends.
#[test]
fn malformed_powers_compare() {
    let (a, b, x) = (sym("a"), sym("b"), sym("x"));
    let one = Expr::normal(system::Power, [x.clone()]);
    let three = Expr::normal(system::Power, [a.clone(), b.clone(), x.clone()]);
    let none = Expr::normal(system::Power, []);
    let values = [
        one,
        three,
        none,
        x.clone(),
        power(a.clone(), b.clone()),
        times(&[a, x]),
    ];
    for p in &values {
        for q in &values {
            assert_eq!(p.user_cmp(q), q.user_cmp(p).reverse(), "{p:?} {q:?}");
        }
    }
}
