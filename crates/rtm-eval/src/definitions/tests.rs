// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rtm_core::Expr;
use rtm_lang::{Contexts, parse};

use super::order::{Shape, more_specific, same_lhs};
use super::{Rule, Rules, TooDeep};

fn expr(src: &str) -> Expr {
    parse(src, &Contexts::default()).unwrap()
}

fn shape(lhs: &Expr) -> Shape {
    Shape::of(lhs, &|| true).unwrap()
}

/// The rules for the left sides `lhs`, entered in this order, the right
/// side of each its number from 1; gives the numbers in the order the
/// rules are tried.
fn order(lhs: &[&str]) -> Vec<i64> {
    let mut rules = Rules::default();
    for (i, l) in lhs.iter().enumerate() {
        let n = i64::try_from(i + 1).unwrap();
        let rule = Rule::new(&expr(l), &Expr::from(n), &|| true).unwrap();
        rules.insert(rule, &|| true).unwrap();
    }
    rules
        .iter()
        .map(|r| {
            let n = r.rhs.expr().as_number().and_then(|n| n.as_integer());
            n.and_then(|n| n.to_i64()).unwrap()
        })
        .collect()
}

/// `(left sides in the order entered, Mathematica's DownValues order)`,
/// checked with Mathematica 15.0.1.
const CASES: &[(&[&str], &[i64])] = &[
    // Literal first; heads, tests and conditions before plain blanks.
    (
        &[
            "f[x_]",
            "f[x_Integer]",
            "f[1]",
            "f[x_?NumberQ]",
            "f[x_ /; x > 0]",
        ],
        &[3, 2, 4, 5, 1],
    ),
    // Names do not matter: the second replaces the first.
    (&["f[x_]", "f[y_]"], &[2]),
    (&["f[x_]", "f[HoldPattern[x_]]"], &[2]),
    // Argument by argument; not comparable, the order entered.
    (&["f[x_, y_]", "f[0, y_]", "f[x_, 0]"], &[2, 3, 1]),
    (&["f[x___]", "f[x__]", "f[x_]"], &[3, 2, 1]),
    (
        &["f[x_Integer]", "f[x_Real]", "f[a | b]", "f[x_String]"],
        &[1, 2, 3, 4],
    ),
    // Conditions on the whole left side.
    (&["f[x_] /; x > 0", "f[x_]", "f[x_] /; x < 0"], &[1, 3, 2]),
    // A repeated name.
    (&["f[x_, y_]", "f[x_, x_]"], &[2, 1]),
    // Calls before _h.
    (
        &["f[g[x_]]", "f[x_g]", "f[_]", "f[g[1]]", "f[g[_Integer]]"],
        &[4, 5, 1, 2, 3],
    ),
    (&["f[x_g]", "f[g[x_]]"], &[2, 1]),
    (&["f[x_?NumberQ]", "f[x_Integer]"], &[1, 2]),
    (
        &["f[x_ /; x > 0]", "f[x_?NumberQ]", "f[x_Integer]"],
        &[1, 2, 3],
    ),
    (
        &["f[x_Integer]", "f[x_Integer /; x > 0]", "f[x_ /; x > 0]"],
        &[2, 1, 3],
    ),
    // Alternatives.
    (&["f[x_]", "f[a | b]", "f[x_Integer | x_Real]"], &[2, 3, 1]),
    // Optional elements; sequences of different lengths.
    (
        &[
            "f[x_, y_]",
            "f[x_, y_:0]",
            "f[x_, y_Integer]",
            "f[x_Integer, y_]",
        ],
        &[3, 4, 1, 2],
    ),
    (&["f[_List]", "f[{x__}]", "f[{x_}]", "f[{}]"], &[4, 3, 2, 1]),
    (&["f[x__]", "f[x_, y_]", "f[x_, y__]"], &[2, 3, 1]),
    // Same left sides: renamed names, conditions included; a name used
    // once is none.
    (
        &[
            "f[x_] /; x > 0",
            "f[y_] /; y > 0",
            "f[x_ /; x > 0]",
            "f[x_]",
            "f[x_]",
        ],
        &[2, 3, 5],
    ),
    (&["f[1]", "f[1.]", "f[1]"], &[3, 2]),
    (&["f[x_]", "f[x_g]", "f[g[x_]]", "f[_g]"], &[3, 4, 1]),
    (
        &["f[g[x_], y_]", "f[x_, g[y_]]", "f[g[x_], g[y_]]"],
        &[3, 1, 2],
    ),
];

#[test]
fn definitions_are_in_mathematicas_order() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(lhs, expected)| {
            let got = order(lhs);
            (got != expected).then(|| format!("{lhs:?}: {got:?}, expected {expected:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn specificity() {
    let more = |p: &str, q: &str| {
        let (p, q) = (expr(p), expr(q));
        let (ps, qs) = (shape(&p), shape(&q));
        more_specific((&p, &ps), (&q, &qs), &|| true).unwrap()
    };
    // Strict: nothing is more specific than itself.
    assert!(!more("f[x_]", "f[y_]"));
    assert!(more("f[1, x_]", "f[_, x_]"));
    assert!(more("f[x_Integer..]", "f[__]"));
    assert!(more("f[x_, PatternSequence[y_, z_]]", "f[x__]"));
    assert!(more("f[x__Integer]", "f[x__]"));
    assert!(!more("f[x__]", "f[x__Integer]"));
    assert!(more("f[_Integer, _Integer]", "f[__Integer]"));
    // A repeated name needs the same pattern.
    assert!(!more("f[1, 1]", "f[x_, x_]"));
    assert!(!more("f[x_, x_, z_]", "f[x_, x_]"));
    // Not comparable.
    assert!(!more("f[x_Integer]", "f[x_ /; x > 0]"));
    assert!(!more("f[x_ /; x > 0]", "f[x_Integer]"));
    assert!(!more("f[Except[0]]", "f[_Integer]"));
}

#[test]
fn sameness() {
    let same = |a: &str, b: &str| {
        let (a, b) = (expr(a), expr(b));
        let (sa, sb) = (shape(&a), shape(&b));
        same_lhs((&a, &sa), (&b, &sb), &|| true).unwrap()
    };
    assert!(same("f[x_, y_]", "f[a_, b_]"));
    assert!(same("f[x_, x_]", "f[y_, y_]"));
    assert!(!same("f[x_, x_]", "f[x_, y_]"));
    assert!(same("f[x_] /; x > 0", "f[y_] /; y > 0"));
    assert!(!same("f[x_] /; x > 0", "f[y_] /; x > 0"));
    assert!(same("f[x_g]", "f[_g]"));
    assert!(same("f[x_, y_]", "f[y_, x_]"));
    assert!(!same("f[x_]", "g[x_]"));
    // Each name is matched with its counterpart wherever it appears.
    assert!(same("f[x_, y_] /; g[y, x]", "f[a_, b_] /; g[b, a]"));
    assert!(!same("f[x_, y_] /; g[x, y]", "f[a_, b_] /; g[b, a]"));
    assert!(same("HoldPattern[f[x_, h[x_]]]", "f[y_, h[y_]]"));
    assert!(same("f[x : g[y_, y_]]", "f[g[z_, z_]]"));
    assert!(!same("f[x_, 1]", "f[x_, 2]"));
}

#[test]
fn deep_left_sides_run_out_of_room() {
    let (p, q) = (expr("f[x_, g[g[a]]]"), expr("f[y_, g[g[b]]]"));
    let none = &|| false;
    assert_eq!(Shape::of(&p, none), Err(TooDeep));
    let (ps, qs) = (shape(&p), shape(&q));
    assert_eq!(more_specific((&p, &ps), (&q, &qs), none), Err(TooDeep));
    // Left sides with different keys differ without a walk; with the same
    // key they are compared, which takes room.
    assert_eq!(same_lhs((&p, &ps), (&q, &qs), none), Ok(false));
    let (r, t) = (expr("f[x_, x_, g[g[a]]]"), expr("f[y_, y_, g[g[a]]]"));
    let (rs, ts) = (shape(&r), shape(&t));
    assert_eq!(same_lhs((&r, &rs), (&t, &ts), none), Err(TooDeep));
    assert_eq!(same_lhs((&r, &rs), (&t, &ts), &|| true), Ok(true));
    assert_eq!(more_specific((&p, &ps), (&q, &qs), &|| true), Ok(false));
    // A definition that cannot be ordered is not added.
    let mut rules = Rules::default();
    let all = &|| true;
    rules
        .insert(Rule::new(&p, &Expr::from(1), all).unwrap(), all)
        .unwrap();
    let rule = Rule::new(&q, &Expr::from(2), all).unwrap();
    assert_eq!(rules.insert(rule, none), Err(TooDeep));
    assert_eq!(rules.remove(&p, none), Err(TooDeep));
    assert_eq!(rules.iter().count(), 1);
}
