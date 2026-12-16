// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checked against Mathematica 14.

use crate::testing::{failure, kernel, messages, value};

fn check(cases: &[(&str, &str)]) {
    let k = kernel(&[]);
    for &(input, expected) in cases {
        assert_eq!(value(&k, input), expected, "{input}");
    }
}

#[test]
fn match_q() {
    check(&[
        ("MatchQ[f[a], f[_]]", "True"),
        ("MatchQ[a, b]", "False"),
        ("MatchQ[a, a]", "True"),
        (
            "{MatchQ[1, x_ /; testInt[x]], MatchQ[a, x_ /; testInt[x]]}",
            "{True, False}",
        ),
        ("MatchQ[f[_]]", "MatchQ[f[_]]"),
    ]);
}

#[test]
fn cases() {
    check(&[
        ("Cases[{a, f[a], b}, _f]", "{f[a]}"),
        // Depth first, a part after its own parts.
        ("Cases[f[g[a], b], _, Infinity]", "{a, g[a], b}"),
        (
            "Cases[f[g[a], b], _, Infinity, Heads -> True]",
            "{f, g, a, g[a], b}",
        ),
        ("Cases[{a, b, a}, a, {1}, 1]", "{a}"),
        ("Cases[{a, {a, {a}}}, a, Infinity, 2]", "{a, a}"),
        ("Cases[{f[1], f[2], g[3]}, f[x_] :> x]", "{1, 2}"),
        ("Cases[f[a, b], a | b -> c]", "{c, c}"),
        ("Cases[a, _]", "{}"),
        ("Cases[{f[a]}, _Symbol, {0, Infinity}]", "{a}"),
        ("Cases[<|x -> 1, y -> b|>, _Integer]", "{1}"),
        // Nothing is evaluated.
        ("Cases[Hold[1 + 1], _Integer, Infinity]", "{1, 1}"),
        ("Cases[{a}]", "Cases[{a}]"),
    ]);
}

#[test]
fn position() {
    check(&[
        ("Position[f[g[a], a], a]", "{{1, 1}, {2}}"),
        // Every level, heads included.
        (
            "Position[{a, {a}}, _]",
            "{{0}, {1}, {2, 0}, {2, 1}, {2}, {}}",
        ),
        ("Position[f[g[a]], _, Heads -> False]", "{{1, 1}, {1}, {}}"),
        ("Position[f[a, a], a, {1}, 1]", "{{1}}"),
        ("Position[{a, {a, {a}}}, a, Infinity, 2]", "{{1}, {2, 1}}"),
        ("Position[<|x -> a|>, a]", "{{Key[x]}}"),
        ("Position[<|x -> f[a]|>, a]", "{{Key[x], 1}}"),
        ("Position[a, a]", "{{}}"),
        ("Position[f[a], a -> b]", "{}"),
    ]);
}

#[test]
fn count_free_member() {
    check(&[
        ("Count[{a, b, a}, a]", "2"),
        ("Count[f[a, g[a]], a, Infinity]", "2"),
        ("Count[f[f], f]", "1"),
        ("Count[f[f], f, {0, 1}, Heads -> True]", "2"),
        ("Count[<|x -> a|>, a]", "1"),
        ("FreeQ[f[a], a]", "False"),
        ("FreeQ[f[a], f]", "False"),
        ("FreeQ[f[a], f, Heads -> False]", "True"),
        ("FreeQ[f[g[a]], a, 1]", "True"),
        ("MemberQ[{a, b}, b]", "True"),
        ("MemberQ[{f[a]}, a]", "False"),
        ("MemberQ[{f[a]}, a, 2]", "True"),
        ("MemberQ[f[a], f, Heads -> True]", "True"),
        ("MemberQ[<|x -> a|>, a]", "True"),
    ]);
}

#[test]
fn delete_cases() {
    check(&[
        ("DeleteCases[{a, b, a}, a]", "{b}"),
        ("DeleteCases[{a, {a, b}}, a, Infinity]", "{{b}}"),
        // Each part is tested as it is in the expression.
        ("DeleteCases[{{a}, b}, a | {}, Infinity]", "{{}, b}"),
        ("DeleteCases[{{a}, a}, a | {a}, Infinity]", "{}"),
        ("DeleteCases[{{a}, a}, a | {a}, Infinity, 1]", "{{}, a}"),
        ("DeleteCases[{a, {a}}, a, {0, Infinity}]", "{{}}"),
        ("DeleteCases[a, a, {0}]", "a"),
        ("DeleteCases[{a, a, a}, a, 1, 2]", "{a}"),
        ("DeleteCases[f[a, g[a]], a, Infinity, 1]", "f[g[a]]"),
        ("DeleteCases[{a, b}, _, {1}, Infinity]", "{}"),
        ("DeleteCases[<|x -> a, y -> b|>, a]", "<|y -> b|>"),
        (
            "DeleteCases[{a, <|x -> a, y -> b|>}, a, Infinity]",
            "{<|y -> b|>}",
        ),
        // A deleted head leaves a Sequence of the arguments.
        (
            "Hold[Evaluate[DeleteCases[f[a, b], f, {1}, Heads -> True]]]",
            "Hold[a, b]",
        ),
        ("DeleteCases[f[a][b], f, {1}, Heads -> True]", "f[a][b]"),
    ]);
}

#[test]
fn errors() {
    let k = kernel(&[]);
    let cases = [
        (
            "MatchQ[a, b, c]",
            failure("MatchQ", "argt", "MatchQ, 3, 1, 2"),
        ),
        ("Cases[]", failure("Cases", "argb", "Cases, 0, 1, 4")),
        ("Count[]", failure("Count", "argb", "Count, 0, 1, 3")),
        ("Cases[{a}, a, x]", failure("Cases", "level", "x")),
        ("Count[{a}, a, x]", failure("Count", "level", "x")),
        (
            "Cases[{a}, a, 1, -1]",
            failure("Cases", "innf", "Cases[{a}, a, 1, -1], 4"),
        ),
        (
            "Count[{a}, a, {1}, 2]",
            failure("Count", "nonopt", "2, 3, Count[{a}, a, {1}, 2]"),
        ),
        ("FreeQ[a, f[x_, x__]]", failure("Pattern", "patv", "x")),
        (
            "MemberQ[{a}, a, Heads -> 1]",
            failure("MemberQ", "opttf", "Heads, 1"),
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(value(&k, input), expected, "{input}");
    }
    assert_eq!(
        messages(&k, "Cases[]"),
        ["Cases::argb: Cases called with 0 arguments; between 1 and 4 arguments are expected."]
    );
}

/// An expression nested `n` deep, `Hold[f[f[…f[a]…]]]`, built without the
/// parser.
fn deep(n: usize) -> rtm_core::Expr {
    use rtm_core::{Expr, SymbolId, system};

    let global = |name: &str| Expr::symbol(SymbolId::intern(name).expect("a name"));
    let f = global("Global`f");
    let mut e = global("Global`a");
    for _ in 0..n {
        e = Expr::normal(f.clone(), [e]);
    }
    Expr::normal(system::Hold, [e])
}

#[test]
fn deep_expressions_stop_safely() {
    use rtm_core::{Expr, SymbolId, system};

    use crate::testing::run;

    let k = kernel(&[]);
    let held = deep(5_000_000);
    let global = |name: &str| Expr::symbol(SymbolId::intern(name).expect("a name"));
    let rule = Expr::normal(system::Rule, [global("Global`b"), global("Global`c")]);
    let infinity = Expr::symbol(system::Infinity);
    let calls = [
        (
            system::Cases,
            vec![held.clone(), global("Global`b"), infinity.clone()],
        ),
        (system::Position, vec![held.clone(), global("Global`b")]),
        (
            system::Count,
            vec![held.clone(), global("Global`b"), infinity.clone()],
        ),
        (system::FreeQ, vec![held.clone(), global("Global`b")]),
        (
            system::MemberQ,
            vec![held.clone(), global("Global`b"), infinity.clone()],
        ),
        (
            system::DeleteCases,
            vec![held.clone(), global("Global`b"), infinity.clone()],
        ),
        (
            system::Replace,
            vec![held.clone(), rule.clone(), infinity.clone()],
        ),
        (system::ReplaceAll, vec![held.clone(), rule.clone()]),
        (system::ReplaceRepeated, vec![held.clone(), rule]),
        (system::N, vec![held.clone()]),
    ];
    // Deeper than the kernel's stack allows: a Failure, not a crash.
    for (f, args) in calls {
        let stopped = run(&k, Expr::normal(f, args));
        assert_eq!(
            stopped.values,
            [failure("General", "stack", "")],
            "{}",
            f.name().short()
        );
        assert_eq!(
            stopped.messages,
            ["General::stack: The evaluation nests too deeply for the kernel's stack."]
        );
    }
    // The kernel goes on.
    assert_eq!(value(&k, "Cases[{a, b}, b]"), "{b}");
}

#[test]
fn deep_patterns_stop_safely() {
    use rtm_core::{Expr, SymbolId, system};

    use crate::testing::run;

    let k = kernel(&[]);
    let global = |name: &str| Expr::symbol(SymbolId::intern(name).expect("a name"));
    let (f, h, a, x) = (
        global("Global`f"),
        global("Global`h"),
        global("Global`a"),
        global("Global`x"),
    );
    let call = |head: &Expr, args: Vec<Expr>| Expr::normal(head.clone(), args);
    let s = |id| Expr::symbol(id);
    let hold = |e: Expr| Expr::normal(system::Hold, [e]);
    let blank = || Expr::normal(system::Blank, Vec::<Expr>::new());
    let named = |name: &Expr| Expr::normal(system::Pattern, [name.clone(), blank()]);
    let stack = failure("General", "stack", "");
    let message = "General::stack: The evaluation nests too deeply for the kernel's stack.";
    // 80 000 levels: the analysis takes the patterns, but matching them
    // goes deeper than the kernel's stack without its check, in debug
    // builds. 5 000 000: deeper than the analysis can go.
    for n in [80_000, 5_000_000] {
        let nest = |inner: Expr| {
            let mut e = inner;
            for _ in 0..n {
                e = call(&f, vec![e]);
            }
            hold(e)
        };
        let (deep_blank, deep_a, deep_x) = (nest(blank()), nest(a.clone()), nest(x.clone()));
        let deep = n > 100_000;
        // Each input, its value when it fits, and whether it may stop.
        let cases = [
            (
                call(&s(system::MatchQ), vec![Expr::from(1), deep_blank.clone()]),
                "False",
                true,
            ),
            (
                call(&s(system::MatchQ), vec![deep_a.clone(), deep_blank]),
                "True",
                true,
            ),
            (
                call(
                    &s(system::MatchQ),
                    vec![
                        call(
                            &s(system::ReplaceAll),
                            vec![
                                a.clone(),
                                call(&s(system::RuleDelayed), vec![named(&x), deep_x]),
                            ],
                        ),
                        hold(blank()),
                    ],
                ),
                "True",
                true,
            ),
            // A left side's names are worked out for ordering when it is
            // defined, and compared with the others' when they are, and
            // when it is removed.
            (
                call(
                    &s(system::SetDelayed),
                    vec![call(&h, vec![named(&x), deep_a.clone()]), Expr::from(1)],
                ),
                "Null",
                true,
            ),
            (
                call(
                    &s(system::SetDelayed),
                    vec![
                        call(&h, vec![named(&global("Global`y")), deep_a.clone()]),
                        Expr::from(2),
                    ],
                ),
                "Null",
                true,
            ),
            (
                call(
                    &s(system::Unset),
                    vec![call(&h, vec![named(&x), deep_a.clone()])],
                ),
                "Null",
                true,
            ),
            // No pattern names: the right side is not gone into.
            (
                call(
                    &s(system::CompoundExpression),
                    vec![
                        call(&s(system::Set), vec![global("Global`v"), deep_a]),
                        call(&s(system::MatchQ), vec![global("Global`v"), hold(blank())]),
                    ],
                ),
                "True",
                false,
            ),
            (
                call(&s(system::ClearAll), vec![h.clone(), global("Global`v")]),
                "Null",
                false,
            ),
        ];
        for (i, (input, fits, may_stop)) in cases.into_iter().enumerate() {
            let out = run(&k, input);
            let stopped = out.messages == [message];
            assert!(
                stopped || out.messages.is_empty(),
                "{n} {i}: {:?}",
                out.messages
            );
            if stopped {
                assert!(may_stop, "{n} {i}");
                // A failed `/.` leaves `MatchQ` a Failure to test.
                let value = if i == 2 { "False" } else { stack.as_str() };
                assert_eq!(out.values, [value], "{n} {i}");
            } else {
                assert!(!deep || !may_stop, "{n} {i}: fit");
                assert_eq!(out.values, [fits], "{n} {i}");
            }
        }
    }
    // The kernel goes on.
    assert_eq!(value(&k, "MatchQ[f[1], f[_]]"), "True");
}

#[test]
fn orderless_heads() {
    let k = kernel(&[]);
    let run = |input: &str| value(&k, input);
    assert_eq!(
        run("SetAttributes[o, Orderless]; ReplaceList[o[c, a, b], o[x_, y__] :> {x, {y}}]"),
        "{{a, {b, c}}, {b, {a, c}}, {c, {a, b}}}"
    );
    assert_eq!(
        run("Cases[{o[a, b], o[b, c], o[c, d]}, o[b, _]]"),
        "{o[a, b], o[b, c]}"
    );
    assert_eq!(run("MatchQ[o[1, a], o[a, _Integer]]"), "True");
    assert_eq!(run("o[a, b, c] /. o[x_, b, y_] :> {x, y}"), "{a, c}");
    assert_eq!(run("Position[{o[a, b], o[c, d]}, o[d, _]]"), "{{2}}");
    // The left side is sorted, `x_` before `g[y_]` in RT-Math's order and
    // after it in Mathematica's, which gives `{g[2], 1}` last: a first
    // match that differs (RFC 0002, deviation 9).
    assert_eq!(
        run(
            "SetAttributes[p, Orderless]; p[x_, g[y_]] := {x, y}; {p[g[1], b], p[b, g[1]], p[g[1], g[2]]}"
        ),
        "{{b, 1}, {b, 1}, {g[1], 2}}"
    );
    // Unlike Mathematica's definitions, attributes count when matching:
    // they may be given after the definitions.
    assert_eq!(
        run("f[q[b, x_]] := x; SetAttributes[q, Orderless]; f[q[a, b]]"),
        "a"
    );
}

#[test]
fn flat_heads() {
    let k = kernel(&[]);
    let run = |input: &str| value(&k, input);
    assert_eq!(
        run("SetAttributes[fl, Flat]; ReplaceList[fl[a, b, c], fl[x_, y_] :> {x, y}]"),
        "{{a, fl[b, c]}, {fl[a, b], c}}"
    );
    assert_eq!(run("MatchQ[fl[a, b, c], fl[a, _]]"), "True");
    // One pass, a single element bare (RFC 0002, deviation 17): Mathematica
    // gives g[fl[a], fl[b]] first.
    assert_eq!(run("fl[x_, y_] := g[x, y]; fl[a, b]"), "g[a, b]");
    assert_eq!(run("fl[a, b, c]"), "g[a, g[b, c]]");
    assert_eq!(
        run("SetAttributes[fo, {Flat, Orderless}]; Cases[{fo[c, a, b]}, fo[a, x_] :> x]"),
        "{fo[b, c]}"
    );
}

#[test]
fn one_identity_heads() {
    let k = kernel(&[]);
    let run = |input: &str| value(&k, input);
    // `Plus`, `Times` and `Power` get `OneIdentity` with arithmetic (step
    // 8), when `a_. x + b_.` should match `x`, `2 x` and `3 + x`.
    assert_eq!(
        run(
            "SetAttributes[di, OneIdentity]; Default[di] = 0; ReplaceList[di[a], di[x_, y_.] :> {x, y}]"
        ),
        "{{di[a], 0}}"
    );
    assert_eq!(run("ReplaceList[a, di[x_, y_.] :> {x, y}]"), "{{a, 0}}");
    // Without a default, `OneIdentity` changes nothing.
    assert_eq!(
        run("SetAttributes[dn, OneIdentity]; MatchQ[a, dn[x_, y_.]]"),
        "False"
    );
}

/// Rules matching part of a call of a `Flat` head, in `/.`, `//.` and
/// definitions only; Mathematica 15's results.
#[test]
fn parts_of_flat_calls() {
    let k = kernel(&[]);
    let run = |input: &str| value(&k, input);
    run(
        "SetAttributes[fl, Flat]; SetAttributes[fo, {Flat, Orderless}]; SetAttributes[o, Orderless]",
    );
    assert_eq!(run("fl[a, b, c] /. fl[a, b] -> x"), "fl[x, c]");
    // Each rule tries the whole and its parts before the next rule.
    assert_eq!(
        run("fl[a, b, c] /. {fl[b, c] -> y, fl[a, b, c] -> w}"),
        "fl[a, y]"
    );
    // The rest of a replaced call is left as it is.
    assert_eq!(
        run("fl[a, b, g[a]] /. {fl[a, b] -> x, g[a] -> z}"),
        "fl[x, g[a]]"
    );
    assert_eq!(
        run("fl[a, b, c] /. fl[x_, y_] /; MatchQ[y, b] :> g[x, y]"),
        "fl[g[a, b], c]"
    );
    assert_eq!(run("fo[c, b, a] /. fo[a, c] -> x"), "fo[b, x]");
    assert_eq!(run("o[a, b, c] /. o[a, c] -> x"), "o[a, b, c]");
    assert_eq!(run("fl[a, b, c] //. fl[a, b] -> fl[b, a]"), "fl[b, a, c]");
    assert_eq!(run("fl[a, b, c, a, b] //. fl[a, b] -> x"), "fl[x, c, x]");
    // Nowhere else.
    assert_eq!(run("Replace[fl[a, b, c], fl[a, b] -> x]"), "fl[a, b, c]");
    assert_eq!(run("MatchQ[fl[a, b, c], fl[a, b]]"), "False");
    assert_eq!(run("Cases[{fl[a, b, c]}, fl[a, b]]"), "{}");
    // Definitions, literal ones too, each rule in turn.
    run("SetAttributes[fd, Flat]; fd[b, c] := y; fd[a, b] := x");
    assert_eq!(run("fd[a, b, c]"), "fd[a, y]");
    run("SetAttributes[fd2, Flat]; fd2[x_Integer, y_Integer] := g[x, y]");
    assert_eq!(run("fd2[a, 1, 2, b]"), "fd2[a, g[1, 2], b]");
    assert_eq!(run("fd2[1, 2, 3]"), "fd2[g[1, 2], 3]");
    run("SetAttributes[fod, {Flat, Orderless}]; fod[a, c] := x");
    assert_eq!(run("fod[c, d, a, e]"), "fod[d, e, x]");
    run("SetAttributes[fe, Flat]; fe[a, b] = 7");
    assert_eq!(run("fe[c, a, b]"), "fe[c, 7]");
}
