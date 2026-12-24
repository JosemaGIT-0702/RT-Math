// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use core::ops::ControlFlow::Break;

use rtm_core::Expr;
use rtm_lang::{Contexts, input_form, parse};

use crate::{NoEvaluation, Pattern, Template, substitute, substitute_scoped};

fn expr(src: &str) -> Expr {
    parse(src, &Contexts::default()).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn print(e: &Expr) -> String {
    input_form(e, &Contexts::default()).to_string()
}

/// `rhs` for the first match of `lhs` against `e`, as `Replace[e, lhs :>
/// rhs]` without evaluation.
fn replaced(e: &str, lhs: &str, rhs: &str) -> Expr {
    let p = Pattern::new(&expr(lhs)).unwrap();
    let template = Template::new(&expr(rhs), p.names());
    let found = p
        .for_each_match(&expr(e), &mut NoEvaluation, |b| {
            Break((template.instantiate(b), substitute(&expr(rhs), b)))
        })
        .unwrap();
    let Break((once, again)) = found else {
        panic!("{lhs} does not match {e}")
    };
    assert_eq!(once, again, "substitute and Template differ");
    once
}

/// `(expr, lhs, rhs, Mathematica's result)`: the right sides are held in
/// Mathematica with `HoldComplete`.
const CASES: &[(&str, &str, &str, &str)] = &[
    // Sequences: spliced among arguments, `Sequence` elsewhere.
    ("f[a, b]", "f[x__]", "x", "Sequence[a, b]"),
    ("f[a]", "f[x__]", "x", "a"),
    ("f[a, b]", "f[x__]", "x[1]", "Sequence[a, b][1]"),
    ("f[a, b]", "f[x__]", "g[x][x]", "g[a, b][a, b]"),
    ("f[a, b]", "f[x__]", "HoldComplete[x]", "HoldComplete[a, b]"),
    (
        "f[a, b]",
        "f[x__]",
        "HoldComplete[{x}, g[0, x, 1]]",
        "HoldComplete[{a, b}, g[0, a, b, 1]]",
    ),
    ("f[]", "f[x___]", "HoldComplete[x]", "HoldComplete[]"),
    ("f[]", "f[x___]", "HoldComplete[g[x]]", "HoldComplete[g[]]"),
    (
        "f[a]",
        "f[x_ | y_]",
        "HoldComplete[{x, y}]",
        "HoldComplete[{a}]",
    ),
    ("f[a]", "f[x_ | y_]", "HoldComplete[y]", "HoldComplete[]"),
    ("f[a]", "f[x_ | y_]", "y", "Sequence[]"),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[\"x\", x, Hold[x], Unevaluated[x]]",
        "HoldComplete[\"x\", 1, Hold[1], Unevaluated[1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[x::usage]",
        "HoldComplete[MessageName[1, \"usage\"]]",
    ),
    ("f[1]", "f[x_]", "<|x -> y|>", "<|1 -> y|>"),
    // Names are replaced everywhere, local variables included.
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[x, x + 1]]",
        "HoldComplete[Function[1, 1 + 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Module[{x}, x]]",
        "HoldComplete[Module[{1}, 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[With[{x = 2}, x]]",
        "HoldComplete[With[{1 = 2}, 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[x_ :> x]",
        "HoldComplete[Pattern[1, _] :> 1]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[x_] := x]",
        "HoldComplete[g[Pattern[1, _]] := 1]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Table[x, {x, 3}]]",
        "HoldComplete[Table[1, {1, 3}]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[x -> x]",
        "HoldComplete[1 -> 1]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[#1 + x]]",
        "HoldComplete[Function[#1 + 1]]",
    ),
    // Local variables of a body with names in it are renamed.
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, x + y]]",
        "HoldComplete[Function[y$, 1 + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[{x, y}, x + y]]",
        "HoldComplete[Function[{1, y$}, 1 + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Module[{y = x}, y]]",
        "HoldComplete[Module[{y = 1}, y]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Block[{x}, x]]",
        "HoldComplete[Block[{1}, 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y_ :> x + y]",
        "HoldComplete[y$_ :> 1 + y$]",
    ),
    (
        "f[a, b]",
        "f[x__]",
        "HoldComplete[Function[y, {x, y}]]",
        "HoldComplete[Function[y$, {a, b, y$}]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[With[{y = 2}, x + y]]",
        "HoldComplete[With[{y$ = 2}, 1 + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Module[{y}, x + y]]",
        "HoldComplete[Module[{y$}, 1 + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Block[{y}, x + y]]",
        "HoldComplete[Block[{y}, 1 + y]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y_ -> x + y]",
        "HoldComplete[y$_ -> 1 + y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[y_] := x + y]",
        "HoldComplete[g[y$_] := 1 + y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[y_] = x + y]",
        "HoldComplete[g[y$_] = 1 + y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, y]]",
        "HoldComplete[Function[y, y]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y_ :> y]",
        "HoldComplete[y_ :> y]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, x]]",
        "HoldComplete[Function[y$, 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[{Function[y, x + y], y}]",
        "HoldComplete[{Function[y$, 1 + y$], y}]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Table[x + y, {y, 3}]]",
        "HoldComplete[Table[1 + y, {y, 3}]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y_ :> x + y /; y > 0]",
        "HoldComplete[y$_ :> 1 + y$ /; y$ > 0]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, Function[z, x + y + z]]]",
        "HoldComplete[Function[y$, Function[z$, 1 + y$ + z$]]]",
    ),
    (
        "f[y]",
        "f[x_]",
        "HoldComplete[Function[y, x + y]]",
        "HoldComplete[Function[y$, y + y$]]",
    ),
    (
        "f[y]",
        "f[x_]",
        "HoldComplete[Module[{y}, x + y]]",
        "HoldComplete[Module[{y$}, y + y$]]",
    ),
    (
        "f[y]",
        "f[x_]",
        "HoldComplete[With[{y = 2}, x + y]]",
        "HoldComplete[With[{y$ = 2}, y + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, x + y, Listable]]",
        "HoldComplete[Function[y$, 1 + y$, Listable]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Compile[{y}, x + y]]",
        "HoldComplete[Compile[{y$}, 1 + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[DynamicModule[{y}, x + y]]",
        "HoldComplete[DynamicModule[{y}, 1 + y]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[y_, x] :> y]",
        "HoldComplete[g[y_, 1] :> y]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[y_ /; y > x] :> y]",
        "HoldComplete[g[y$_ /; y$ > 1] :> y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[y_] ^:= x + y]",
        "HoldComplete[g[y$_] ^:= 1 + y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[h /: g[y_] := x + y]",
        "HoldComplete[h /: g[y$_] := 1 + y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[With[{y = x}, y]]",
        "HoldComplete[With[{y = 1}, y]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[With[{y = x}, y + x]]",
        "HoldComplete[With[{y$ = 1}, y$ + 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, x + y][y]]",
        "HoldComplete[Function[y$, 1 + y$][y]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[Null, x + #, HoldAll]]",
        "HoldComplete[Function[Null, 1 + #1, HoldAll]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Module[{y = 1, z}, x + y + z]]",
        "HoldComplete[Module[{y$ = 1, z$}, 1 + y$ + z$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y_ :> Function[y, x]]",
        "HoldComplete[y$_ :> Function[y$, 1]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Context`y_ :> x + Context`y]",
        "HoldComplete[Context`y$_ :> 1 + Context`y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y$_ :> x + y$]",
        "HoldComplete[y$_ :> 1 + y$]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[{y_, z__} :> x]",
        "HoldComplete[{y$_, z$__} :> 1]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[y : g[_] :> x]",
        "HoldComplete[y$ : g[_] :> 1]",
    ),
    (
        "f[1, 2]",
        "f[x_, y_]",
        "HoldComplete[Function[y, x]]",
        "HoldComplete[Function[2, 1]]",
    ),
    (
        "f[1, z]",
        "f[x_, w_]",
        "HoldComplete[Function[z, x + w]]",
        "HoldComplete[Function[z$, 1 + z]]",
    ),
    // A name counts where a construct inside introduces it, which it does
    // not for a function (see SCOPED).
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, Function[x, 1]]]",
        "HoldComplete[Function[y$, Function[1, 1]]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, Module[{x}, 1]]]",
        "HoldComplete[Function[y$, Module[{1}, 1]]]",
    ),
    // Renaming goes on into the constructs inside, but not into initial
    // values or the rest of the left side of a rule.
    (
        "f[y]",
        "f[x_]",
        "HoldComplete[f[y_, y] :> x]",
        "HoldComplete[f[y$_, y] :> y]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, x + Function[z, y + z]]]",
        "HoldComplete[Function[y$, 1 + Function[z$, y$ + z$]]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[With[{y = 1}, {z = x}, z + y]]",
        "HoldComplete[With[{y$ = 1}, {z$ = 1}, z$ + y$]]",
    ),
    (
        "f[y]",
        "f[x_]",
        "HoldComplete[With[{y = y}, x + y]]",
        "HoldComplete[With[{y$ = y}, y + y$]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[Function[y, Function[x, x]]]",
        "HoldComplete[Function[y$, Function[1, 1]]]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[g[y_ /; y > x] -> 2]",
        "HoldComplete[g[y$_ /; y$ > 1] -> 2]",
    ),
    (
        "f[1]",
        "f[x_]",
        "HoldComplete[With[{y = 1}, Function[x, x]]]",
        "HoldComplete[With[{y$ = 1}, Function[1, 1]]]",
    ),
];

#[test]
fn substitutes_as_mathematica() {
    let mut wrong = Vec::new();
    for &(e, lhs, rhs, expected) in CASES {
        let got = replaced(e, lhs, rhs);
        if got != expr(expected) {
            wrong.push(format!(
                "{e} /. {lhs} :> {rhs}: {}, expected {expected}",
                print(&got)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn fixed_templates() {
    assert!(Template::new(&expr("g[a, {b}]"), &[]).is_fixed());
    let p = Pattern::new(&expr("f[x_]")).unwrap();
    assert!(Template::new(&expr("g[a, {b}]"), p.names()).is_fixed());
    assert!(!Template::new(&expr("g[a, {x}]"), p.names()).is_fixed());
    // The expression it was made from, before renaming.
    let t = Template::new(&expr("Function[y, x + y]"), p.names());
    assert_eq!(t.expr(), &expr("Function[y, x + y]"));
}

#[test]
fn unmatched_names_stay() {
    // Names that are not the pattern's are left alone.
    assert_eq!(replaced("f[1]", "f[x_]", "g[x, z]"), expr("g[1, z]"));
}

#[test]
fn deep_templates_run_out_of_room() {
    use crate::PatternErrorKind;
    use crate::pattern::tests::budget;

    let p = Pattern::new(&expr("x_")).unwrap();
    let rhs = expr("g[g[g[x]]]");
    // Three levels to rename and three to analyze.
    let e = Template::guarded(&rhs, p.names(), &budget(5)).expect_err("too deep");
    assert_eq!(e.kind(), PatternErrorKind::TooDeep);
    let t = Template::guarded(&rhs, p.names(), &budget(6)).unwrap();
    // Three levels to fill in.
    let flow = p.for_each_match(&expr("1"), &mut NoEvaluation, |b| {
        assert_eq!(t.instantiate_guarded(b, &budget(2)), None);
        Break(t.instantiate_guarded(b, &budget(3)))
    });
    assert_eq!(flow, Ok(Break(Some(expr("g[g[g[1]]]")))));
    // Without names, nothing is gone into.
    assert!(Template::guarded(&rhs, &[], &budget(0)).unwrap().is_fixed());
}

/// `(body, parameters, values, Mathematica's result)` for
/// [`Template::scoped`], as `Function[parameters, body][values]` gives it
/// (Mathematica 15, bodies held with `Hold` where they would evaluate).
const SCOPED: &[(&str, &str, &str, &str)] = &[
    ("Function[y, x + y]", "x", "1", "Function[y$, 1 + y$]"),
    ("Function[y, x + y]", "x", "y", "Function[y$, y + y$]"),
    ("Function[y, x]", "x", "y", "Function[y$, y]"),
    ("Function[y, 1]", "x", "y", "Function[y, 1]"),
    ("Function[{y}, x + y]", "x", "y", "Function[{y$}, y + y$]"),
    ("Function[y$, x + y$]", "x", "y$", "Function[y$, y$ + y$]"),
    // A construct with the parameter as a local variable keeps it.
    ("{x, Function[x, x]}", "x", "1", "{1, Function[x, x]}"),
    ("Function[{x, y}, x]", "x", "1", "Function[{x, y}, x]"),
    ("Hold[Module[{x}, x]]", "x", "1", "Hold[Module[{x}, x]]"),
    ("Hold[With[{x = 2}, x]]", "x", "1", "Hold[With[{x = 2}, x]]"),
    ("Hold[x_ -> x]", "x", "1", "Hold[x_ -> x]"),
    (
        "Hold[Module[{y}, x + y]]",
        "x",
        "y",
        "Hold[Module[{y$}, y + y$]]",
    ),
    (
        "Hold[With[{y = 2}, x + y]]",
        "x",
        "y",
        "Hold[With[{y$ = 2}, y + y$]]",
    ),
    ("Hold[y_ :> x + y]", "x", "y", "Hold[y$_ :> y + y$]"),
    ("Hold[f[y_] := x + y]", "x", "y", "Hold[f[y$_] := y + y$]"),
    // `Block` and `Table` are not scoping constructs here.
    (
        "Hold[Block[{y}, x + y]]",
        "x",
        "y",
        "Hold[Block[{y}, y + y]]",
    ),
    (
        "Hold[Table[x + y, {y, 3}]]",
        "x",
        "y",
        "Hold[Table[y + y, {y, 3}]]",
    ),
    // Slots are not names.
    ("(x + #1 &)", "x", "#1", "#1 + #1 &"),
    // A value goes in as it is, a sequence too.
    (
        "HoldComplete[x]",
        "x",
        "Sequence[1, 2]",
        "HoldComplete[Sequence[1, 2]]",
    ),
    ("{x, y}", "{x, y}", "{1, 2}", "{1, 2}"),
    // Initial values are out of a construct's reach.
    ("Hold[With[{x = x}, x]]", "x", "1", "Hold[With[{x = 1}, x]]"),
    (
        "Hold[With[{x := x}, x]]",
        "x",
        "1",
        "Hold[With[{x := 1}, x]]",
    ),
    (
        "Hold[Module[{x, z = x}, x]]",
        "x",
        "1",
        "Hold[Module[{x, z = 1}, x]]",
    ),
    (
        "Hold[With[{y = y}, x + y]]",
        "x",
        "y",
        "Hold[With[{y$ = y}, y + y$]]",
    ),
    (
        "Hold[Module[{y, z = y}, x]]",
        "x",
        "y",
        "Hold[Module[{y$, z$ = y}, y]]",
    ),
    (
        "Hold[With[{y := 2}, x + y]]",
        "x",
        "y",
        "Hold[With[{y$ := 2}, y + y$]]",
    ),
    // Several lists of variables are nested `With`s.
    (
        "Hold[With[{y = 1}, {z = y}, x + z]]",
        "x",
        "y",
        "Hold[With[{y$ = 1}, {z$ = y$}, y + z$]]",
    ),
    (
        "Hold[With[{y = 1}, {z = x}, z]]",
        "x",
        "y",
        "Hold[With[{y$ = 1}, {z = y}, z]]",
    ),
    (
        "Hold[With[{y = 1}, {x = 2}, x + y]]",
        "x",
        "1",
        "Hold[With[{y = 1}, {x = 2}, x + y]]",
    ),
    (
        "Hold[With[{y = 1}, {z = x}, z + y]]",
        "x",
        "1",
        "Hold[With[{y$ = 1}, {z$ = 1}, z$ + y$]]",
    ),
    (
        "Hold[With[{y = 1}, {y = 2}, x + y]]",
        "x",
        "y",
        "Hold[With[{y$ = 1}, {y$ = 2}, y + y$]]",
    ),
    // A function's attributes are out of its reach.
    (
        "Hold[Function[y, x, HoldAll]]",
        "x",
        "y",
        "Hold[Function[y$, y, HoldAll]]",
    ),
    (
        "Hold[Function[x, 2, x]]",
        "x",
        "1",
        "Hold[Function[x, 2, 1]]",
    ),
    (
        "Hold[Function[Null, x]]",
        "x",
        "1",
        "Hold[Function[Null, 1]]",
    ),
    // Only a free name renames, and renaming goes on inside.
    (
        "Hold[With[{y = 1}, With[{x = 2}, x]]]",
        "x",
        "1",
        "Hold[With[{y = 1}, With[{x = 2}, x]]]",
    ),
    (
        "Hold[Function[y, Function[x, x]]]",
        "x",
        "1",
        "Hold[Function[y, Function[x, x]]]",
    ),
    (
        "Hold[Function[y, Function[x, 1]]]",
        "x",
        "1",
        "Hold[Function[y, Function[x, 1]]]",
    ),
    (
        "Hold[Function[y, x_ -> x]]",
        "x",
        "1",
        "Hold[Function[y, x_ -> x]]",
    ),
    (
        "Hold[Function[y, With[{z = x}, z]]]",
        "x",
        "1",
        "Hold[Function[y$, With[{z = 1}, z]]]",
    ),
    (
        "Hold[Function[y, x + Function[z, y + z]]]",
        "x",
        "1",
        "Hold[Function[y$, 1 + Function[z$, y$ + z$]]]",
    ),
    (
        "Hold[Function[y, Function[z, y + z]]]",
        "x",
        "1",
        "Hold[Function[y, Function[z, y + z]]]",
    ),
    // Rules: the left side but for pattern names and conditions is out of reach.
    ("Hold[{x_ -> x, x}]", "x", "1", "Hold[{x_ -> x, 1}]"),
    ("Hold[x_ /; x > 0 -> x]", "x", "1", "Hold[x_ /; x > 0 -> x]"),
    ("Hold[f[x_, x] -> 2]", "x", "1", "Hold[f[x_, 1] -> 2]"),
    ("Hold[f[y_, x] -> 2]", "x", "1", "Hold[f[y_, 1] -> 2]"),
    ("Hold[f[y_, x] -> y]", "x", "1", "Hold[f[y_, 1] -> y]"),
    ("Hold[f[y_, x] -> x]", "x", "1", "Hold[f[y$_, 1] -> 1]"),
    (
        "Hold[f[y_ /; y > x] -> 2]",
        "x",
        "1",
        "Hold[f[y$_ /; y$ > 1] -> 2]",
    ),
    ("Hold[f[y_:x] -> y]", "x", "1", "Hold[f[y_:1] -> y]"),
    ("Hold[f[y_, x] := 2]", "x", "y", "Hold[f[y_, y] := 2]"),
    ("Hold[f[y_, y] :> x]", "x", "y", "Hold[f[y$_, y] :> y]"),
    (
        "Hold[f[y_] :> x /; y > 0]",
        "x",
        "y",
        "Hold[f[y$_] :> y /; y$ > 0]",
    ),
    ("Hold[Pattern[x, _]]", "x", "1", "Hold[Pattern[1, _]]"),
    ("Hold[x = 2]", "x", "1", "Hold[1 = 2]"),
    ("Hold[x[a_] := 2]", "x", "1", "Hold[1[a_] := 2]"),
    // Mathematica gives `f[y$_ /; y$ > 1, x$_] -> 2`, which changes what
    // the condition means.
    (
        "Hold[f[y_ /; y > x, x_] -> 2]",
        "x",
        "1",
        "Hold[f[y_ /; y > x, x_] -> 2]",
    ),
];

#[test]
fn scoped_templates_substitute_as_function_does() {
    for &(body, names, values, expected) in SCOPED {
        let names = expr(names);
        let names: Vec<_> = if names.has_head(rtm_core::system::List) {
            names
                .args()
                .iter()
                .map(|n| n.as_symbol().unwrap())
                .collect()
        } else {
            vec![names.as_symbol().unwrap()]
        };
        let values = expr(values);
        let values = if values.has_head(rtm_core::system::List) && names.len() > 1 {
            values.args().to_vec()
        } else {
            vec![values]
        };
        let got = substitute_scoped(&expr(body), &names, &values, &|| true).unwrap();
        assert_eq!(print(&got), expected, "{body}");
    }
}

/// `for_each_expr` gives every expression handle a template holds.
#[test]
fn every_expression_held_is_visited() {
    // `t$2` is temporary, so that a handle never given shows too.
    rtm_core::SymbolId::intern_temporary("Global`t$2").unwrap();
    for (lhs, rhs) in [
        ("f[x_]", "g[x, t$2]"),
        (
            "f[x_, y__]",
            "HoldComplete[Function[z, x + z + t$2], <|\"a\" -> y|>]",
        ),
        ("f[x_]", "With[{y = t$2}, x + y]"),
        ("f[x_]", "t$2"),
        ("f[t$2_]", "t$2"),
    ] {
        let p = Pattern::new(&expr(lhs)).unwrap();
        let t = Template::new(&expr(rhs), p.names());
        // As a rule holds them.
        let missed = crate::test_util::unaccounted(|f| {
            p.for_each_expr(f);
            t.for_each_expr(f);
        });
        assert!(missed.is_empty(), "{rhs}: {missed:?}");
    }
}
