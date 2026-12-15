// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use core::ops::ControlFlow;

use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_lang::{Contexts, MAX_DEPTH, input_form, parse};
use rtm_num::{Number, Rational};

use crate::Pattern;

/// `e` with the atoms evaluation makes: `<|...|>`, `Rational[n, d]` and
/// `Complex[re, im]` written as calls become associations and numbers.
fn evaluated(e: &Expr) -> Expr {
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    let head = evaluated(head);
    let args: Vec<Expr> = args.iter().map(evaluated).collect();
    let numbers =
        || -> Option<Vec<Number>> { args.iter().map(|a| a.as_number().cloned()).collect() };
    if head.is_symbol(system::Association)
        && let Ok(a) = Expr::association(args.clone())
    {
        return a;
    }
    if head.is_symbol(system::Rational)
        && let Some([n, d]) = numbers().as_deref()
        && let (Some(n), Some(d)) = (n.as_integer(), d.as_integer())
    {
        return Rational::new(n.clone(), d.clone()).unwrap().into();
    }
    if head.is_symbol(system::Complex)
        && let Some([re, im]) = numbers().as_deref()
    {
        return Number::complex(re.clone(), im.clone()).unwrap().into();
    }
    Expr::normal(head, args)
}

fn expr(src: &str) -> Expr {
    evaluated(&parse(src, &Contexts::default()).unwrap())
}

fn pattern(src: &str) -> Pattern {
    Pattern::new(&expr(src)).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn name(short: &str) -> SymbolId {
    SymbolId::intern(&format!("Global`{short}")).unwrap()
}

/// Every match of `p` against `e`, written as Mathematica writes
/// `ReplaceList[e, p :> {{n1}, {n2}, ...}]` in `InputForm`, for the names
/// `names`.
fn replace_list(e: &str, p: &str, names: &str) -> String {
    let names: Vec<SymbolId> = names.split_whitespace().map(name).collect();
    let mut all = Vec::new();
    let flow = pattern(p).for_each_match(&expr(e), |b| {
        let values = names.iter().map(|&n| {
            let value = b.get(n).unwrap_or_default();
            Expr::normal(system::List, value.iter().cloned())
        });
        all.push(Expr::normal(system::List, values));
        ControlFlow::<()>::Continue(())
    });
    assert!(flow.is_continue());
    let all = Expr::normal(system::List, all);
    input_form(&all, &Contexts::default()).to_string()
}

/// Expression, pattern, names, and Mathematica 15.0's
/// `ReplaceList[expr, pattern :> {{name1}, {name2}, ...}]` in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str, &str, &str)] = &[
    ("f[a, b, c]", "f[x__, y__]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}}"),
    ("f[a, b, c]", "f[x___, y___]", "x y", "{{{}, {a, b, c}}, {{a}, {b, c}}, {{a, b}, {c}}, {{a, b, c}, {}}}"),
    ("f[a, b, c]", "f[x___, b, y___]", "x y", "{{{a}, {c}}}"),
    ("f[a, b, c]", "f[__, x_, ___]", "x", "{{{b}}, {{c}}}"),
    ("f[a, b]", "f[x_, y_, z___]", "x y z", "{{{a}, {b}, {}}}"),
    ("f[a]", "f[x_, y_]", "x y", "{}"),
    ("f[]", "f[x___]", "x", "{{{}}}"),
    ("f[]", "f[]", "", "{{}}"),
    ("f[a]", "f[]", "", "{}"),
    ("f[a, 1, b, 2]", "f[___, x_Integer, ___]", "x", "{{{1}}, {{2}}}"),
    ("f[1, 2, b]", "f[x__Integer, y___]", "x y", "{{{1}, {2, b}}, {{1, 2}, {b}}}"),
    ("f[a, 1, 2]", "f[x__Integer, y___]", "x y", "{}"),
    ("f[g[a], h[b], g[c]]", "f[___, g[x_], ___]", "x", "{{{a}}, {{c}}}"),
    ("f[g[a, b], c]", "f[g[x__], y_]", "x y", "{{{a, b}, {c}}}"),
    ("f[a, b, c]", "f[_, _]", "", "{}"),
    ("f[a, b, c]", "f[a, _, c]", "", "{{}}"),
    ("f[a, b, c]", "f[a, __, d]", "", "{}"),
    ("f[a][b]", "_f", "", "{}"),
    ("f[a][b]", "_[_][_]", "", "{{}}"),
    ("f[a][b]", "h_[x_]", "h x", "{{{f[a]}, {b}}}"),
    ("f[a][b]", "_f[a]", "", "{}"),
    ("f[a]", "Blank[_]", "", "{}"),
    ("g[1][2]", "Blank[g[1]]", "", "{{}}"),
    ("x", "_Symbol", "", "{{}}"),
    ("Integer", "_Symbol", "", "{{}}"),
    ("\"s\"", "_String", "", "{{}}"),
    ("1", "_Integer", "", "{{}}"),
    ("1.5", "_Real", "", "{{}}"),
    ("f[a]", "_[]", "", "{}"),
    ("3", "_[___]", "", "{}"),
    ("\"s\"", "_[___]", "", "{}"),
    ("g[a, b][c, d]", "g[x__, ___][y__, ___]", "x y", "{{{a}, {c}}, {{a, b}, {c}}, {{a}, {c, d}}, {{a, b}, {c, d}}}"),
    ("f[g[a, b], g[c, d]]", "f[g[x__, ___], g[y__, ___]]", "x y", "{{{a}, {c}}, {{a}, {c, d}}, {{a, b}, {c}}, {{a, b}, {c, d}}}"),
    ("f[a][b, c]", "(x_ | f[x_])[y__, ___]", "x y", "{{{f[a]}, {b}}, {{a}, {b}}, {{f[a]}, {b, c}}, {{a}, {b, c}}}"),
    ("f[a, a]", "f[x_, x_]", "x", "{{{a}}}"),
    ("f[a, b]", "f[x_, x_]", "x", "{}"),
    ("f[a, b, a, b]", "f[x__, x__]", "x", "{{{a, b}}}"),
    ("f[a, b, a, b]", "f[x___, x___]", "x", "{{{a, b}}}"),
    ("f[a]", "f[x__, x__]", "x", "{}"),
    ("f[a, g[a]]", "f[x_, g[x_]]", "x", "{{{a}}}"),
    ("f[a, g[b]]", "f[x_, g[x_]]", "x", "{}"),
    ("f[1, 1.]", "f[x_, x_]", "x", "{}"),
    ("f[a, a]", "f[x_, x_Integer]", "x", "{}"),
    ("f[1, 1]", "f[x_, x_Integer]", "x", "{{{1}}}"),
    ("f[a, a]", "f[x : PatternSequence[_], x_]", "x", "{{{a}}}"),
    ("f[a, a]", "f[x : a, x_]", "x", "{{{a}}}"),
    ("f[a, b, c]", "f[(x__ | z_), y___]", "x z y", "{{{a}, {}, {b, c}}, {{}, {a}, {b, c}}, {{a, b}, {}, {c}}, {{a, b, c}, {}, {}}}"),
    ("f[a, b, c]", "f[x : (__ | z_), y___]", "x z y", "{{{a}, {}, {b, c}}, {{a}, {a}, {b, c}}, {{a, b}, {}, {c}}, {{a, b, c}, {}, {}}}"),
    ("f[a, b]", "f[(a | _), y___]", "y", "{{{b}}}"),
    ("f[a, b]", "f[(_ | a), y___]", "y", "{{{b}}}"),
    ("f[a, b]", "f[(x_ | _), y___]", "x y", "{{{a}, {b}}, {{}, {b}}}"),
    ("f[a, b, c]", "f[(PatternSequence[__, __] | z), y___]", "y", "{{{c}}, {{}}, {{}}}"),
    ("f[a, b, c]", "f[x : (__ | PatternSequence[_]), y___]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}, {{a, b, c}, {}}}"),
    ("f[a, b]", "f[x : (PatternSequence[_, _] | _), y___]", "x y", "{{{a}, {b}}, {{a, b}, {}}}"),
    ("f[a]", "f[y_ | y_]", "y", "{{{a}}, {{a}}}"),
    ("a", "y_ | z_", "y z", "{{{a}, {}}, {{}, {a}}}"),
    ("f[a, b, c]", "f[x__, PatternSequence[y_, z_] | w_]", "x y z w", "{{{a}, {b}, {c}, {}}, {{a, b}, {}, {}, {c}}}"),
    ("f[a, b, c]", "f[(PatternSequence[x__, __] | PatternSequence[__, __]), y___]", "x y", "{{{a}, {c}}, {{}, {c}}, {{a}, {}}, {{a, b}, {}}, {{}, {}}, {{}, {}}}"),
    ("f[a]", "f[Alternatives[]]", "", "{}"),
    ("f[a, b]", "f[x__ | (y_ | z__)]", "x y z", "{{{a, b}, {}, {}}, {{}, {}, {a, b}}}"),
    ("f[a, b, c]", "f[PatternSequence[x__, y___], z___]", "x y z", "{{{a}, {}, {b, c}}, {{a}, {b}, {c}}, {{a, b}, {}, {c}}, {{a}, {b, c}, {}}, {{a, b}, {c}, {}}, {{a, b, c}, {}, {}}}"),
    ("f[a, b, c]", "f[PatternSequence[__, __], y___]", "y", "{{{c}}, {{}}, {{}}}"),
    ("f[a, b, c]", "f[PatternSequence[x_, y_], z_]", "x y z", "{{{a}, {b}, {c}}}"),
    ("f[a]", "f[PatternSequence[]]", "", "{}"),
    ("f[]", "f[PatternSequence[]]", "", "{{}}"),
    ("f[a, b]", "f[x : PatternSequence[_, _]]", "x", "{{{a, b}}}"),
    ("f[a, b, c]", "f[x : PatternSequence[_, y__]]", "x y", "{{{a, b, c}, {b, c}}}"),
    ("f[a, b, c]", "f[PatternSequence[x_, PatternSequence[y_, z_]]]", "x y z", "{{{a}, {b}, {c}}}"),
    ("a", "PatternSequence[x_]", "x", "{{{a}}}"),
    ("f[a, b, c]", "f[___, x : Except[b], ___]", "x", "{{{a}}, {{c}}}"),
    ("f[1, a, 2]", "f[___, x : Except[1, _Integer], ___]", "x", "{{{2}}}"),
    ("f[a]", "f[Except[b, x_ : 1]]", "x", "{{{a}}}"),
    ("f[a, b]", "f[Except[c]]", "", "{}"),
    ("f[]", "f[Except[c]]", "", "{}"),
    ("f[1]", "f[Except[x_String, y_]]", "x y", "{{{}, {1}}}"),
    ("f[a]", "f[Except[b, Except[c, _]]]", "", "{{}}"),
    ("f[a, a]", "f[x_, Except[x_]]", "x", "{}"),
    ("f[a, b]", "f[x_, Except[x_]]", "x", "{{{a}}}"),
    ("f[a, b]", "f[Except[a], y___]", "y", "{}"),
    ("x_", "Verbatim[x_]", "", "{{}}"),
    ("a", "Verbatim[x_]", "", "{}"),
    ("f[x_]", "f[Verbatim[x_]]", "", "{{}}"),
    ("f[a]", "HoldPattern[f[x_]]", "x", "{{{a}}}"),
    ("f[a, b]", "Verbatim[f][x__]", "x", "{{{a, b}}}"),
    ("f[a, b]", "Verbatim[_][x__]", "x", "{}"),
    ("<|a -> 1|>", "<|a -> x_|>", "x", "{{{1}}}"),
    ("<|a -> 1, b -> 2|>", "<|b -> _, a -> _|>", "", "{}"),
    ("<|a -> 1, b -> 2|>", "Association[x__]", "x", "{{{a -> 1, b -> 2}}}"),
    ("<|a :> 1|>", "<|a -> _|>", "", "{}"),
    ("<||>", "_[]", "", "{{}}"),
    ("<||>", "Association[]", "", "{{}}"),
    ("<|a -> 1|>", "_Association", "", "{{}}"),
    ("<|a -> 1, b -> 2|>", "h_[___, k_ -> 2, ___]", "h k", "{{{Association}, {b}}}"),
    ("Rational[1, 2]", "_[_, _]", "", "{{}}"),
    ("Rational[1, 2]", "h_[x__]", "h x", "{{{Rational}, {1, 2}}}"),
    ("Rational[1, 2]", "Rational[x_, 2]", "x", "{{{1}}}"),
    ("Rational[1, 2]", "_Rational", "", "{{}}"),
    ("Rational[1, 2]", "f[x_, y_]", "x y", "{}"),
    ("Complex[2, 3]", "h_[x_, y_]", "h x y", "{{{Complex}, {2}, {3}}}"),
    ("Complex[2, 3]", "_Complex", "", "{{}}"),
    ("Complex[1.5, 2.5]", "Complex[x_Real, _]", "x", "{{{1.5}}}"),
    ("3", "Rational[_, _]", "", "{}"),
];

/// Patterns of [`CASES`] with constructs the matcher does not have yet.
const NOT_YET: &[&str] = &[
    // Optional: Phase 2 step 4c.
    "f[Except[b, x_ : 1]]",
];

#[test]
fn matches_as_mathematica() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter(|(_, p, _, _)| !NOT_YET.contains(p))
        .filter_map(|&(e, p, names, expected)| {
            let got = replace_list(e, p, names);
            (got != expected).then(|| format!("{e} against {p}: {got}, expected {expected}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn matches() {
    let p = pattern("f[x_, y__]");
    assert!(p.matches(&expr("f[a, b]")));
    assert!(!p.matches(&expr("f[a]")));
    assert!(!p.matches(&expr("g[a, b]")));
    assert!(pattern("f[a]").matches(&expr("f[a]")));
}

#[test]
fn bindings() {
    let p = pattern("f[x_, y___, z_ | w_]");
    let flow = p.for_each_match(&expr("f[a, b, c]"), |b| {
        let values: Vec<_> = b.iter().map(|(n, v)| (n, v.map(<[Expr]>::len))).collect();
        assert_eq!(
            values,
            [
                (name("x"), Some(1)),
                (name("y"), Some(1)),
                (name("z"), Some(1)),
                (name("w"), None)
            ]
        );
        assert_eq!(b.get(name("y")), Some(&[expr("b")][..]));
        // Not a name of the pattern.
        assert_eq!(b.get(name("a")), None);
        ControlFlow::Break(7)
    });
    assert_eq!(flow, ControlFlow::Break(7));
}

#[test]
fn sequences_share_the_arguments() {
    let e = expr("f[a, b, c, d]");
    let _ = pattern("f[_, x__]").for_each_match(&e, |b| {
        let x = b.get(name("x")).unwrap();
        assert_eq!(x.as_ptr(), e.args()[1..].as_ptr());
        ControlFlow::Break(())
    });
}

#[test]
fn break_stops_matching() {
    let mut calls = 0;
    let flow = pattern("f[x___, y___]").for_each_match(&expr("f[a, b, c]"), |_| {
        calls += 1;
        if calls == 2 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert!(flow.is_break());
    assert_eq!(calls, 2);
}

#[test]
fn long_and_deep_patterns() {
    // Many arguments: 10 000 blanks, then a sequence.
    let n = 10_000;
    let blanks = vec![Expr::normal(system::Blank, []); n];
    let x = Expr::normal(
        system::Pattern,
        [
            Expr::symbol(name("x")),
            Expr::normal(system::BlankSequence, []),
        ],
    );
    let p = Pattern::new(&Expr::normal(name("f"), blanks.into_iter().chain([x]))).unwrap();
    let e = Expr::normal(name("f"), (0..=n as i64).map(Expr::from));
    assert!(p.matches(&e));
    // As deep as the parser allows.
    let (mut p, mut e) = (String::from("x_"), String::from("a"));
    for _ in 0..MAX_DEPTH - 2 {
        p = format!("g[{p}]");
        e = format!("g[{e}]");
    }
    assert!(pattern(&p).matches(&expr(&e)));
}

#[test]
fn held_rationals_are_not_numbers() {
    // RFC 0002 deviation 16: the held call Rational[1, 2] and the number
    // 1/2 are different literals, though Mathematica matches them.
    let number = expr("Rational[1, 2]");
    let held = parse("Rational[1, 2]", &Contexts::default()).unwrap();
    assert!(number.is_atom() && !held.is_atom());
    assert!(!Pattern::new(&held).unwrap().matches(&number));
    assert!(!Pattern::new(&number).unwrap().matches(&held));
    // With blanks, both match by their parts.
    let p = pattern("Rational[x_, 2]");
    assert!(p.matches(&number) && p.matches(&held));
}
