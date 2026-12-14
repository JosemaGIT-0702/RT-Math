// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Printer tests, and the round trip expression → text → expression.

use proptest::prelude::*;
use rtm_core::{SymbolId, system};
use rtm_num::{Integer, Number, Rational, Real};

use super::*;
use crate::parser::parse;

fn ff(expr: &Expr) -> String {
    full_form(expr, &Contexts::default()).to_string()
}

fn sym(name: &str) -> Expr {
    Expr::symbol(SymbolId::intern(name).unwrap())
}

fn num(literal: &str) -> Expr {
    Expr::number(literal.parse::<Number>().unwrap())
}

fn string_text(s: &str) -> String {
    let mut out = String::new();
    write_string(&mut out, s).unwrap();
    out
}

#[test]
fn numbers() {
    // Mathematica's FullForm (checked 2026-12-09).
    assert_eq!(ff(&num("-7")), "-7");
    assert_eq!(ff(&num("1.5")), "1.5`");
    assert_eq!(ff(&num("-1.5")), "-1.5`");
    assert_eq!(ff(&num("0.")), "0.`");
    assert_eq!(ff(&num("1.*^20")), "1.`*^20");
    assert_eq!(ff(&num("1.*^-20")), "1.`*^-20");
    assert_eq!(ff(&num("1.5`30")), "1.5`30.");
    assert_eq!(ff(&num("2.5`30*^40")), "2.5`30.*^40");
    let third = Rational::new(Integer::from(-1), Integer::from(3)).unwrap();
    assert_eq!(ff(&Expr::number(third)), "Rational[-1, 3]");
}

#[test]
fn associations() {
    // Mathematica's FullForm (checked 2026-12-14):
    // FullForm[<|a -> 1, b :> 2|>] is Association[Rule[a, 1], RuleDelayed[b, 2]].
    let (a, b) = (sym("Global`a"), sym("Global`b"));
    let rules = [
        Expr::normal(system::Rule, [a.clone(), Expr::from(1)]),
        Expr::normal(system::RuleDelayed, [b, Expr::from(2)]),
    ];
    let e = Expr::association(rules).unwrap();
    assert_eq!(ff(&e), "Association[Rule[a, 1], RuleDelayed[b, 2]]");
    assert_eq!(ff(&Expr::association([]).unwrap()), "Association[]");
    let inside = Expr::normal(system::List, [e.clone(), a]);
    assert_eq!(
        ff(&inside),
        "List[Association[Rule[a, 1], RuleDelayed[b, 2]], a]"
    );
}

/// The complex number `re + im I`.
fn complex(re: &str, im: &str) -> Expr {
    let part = |s: &str| match s.split_once('/') {
        Some((n, d)) => {
            Number::from(Rational::new(n.parse().unwrap(), d.parse().unwrap()).unwrap())
        }
        None => s.parse().unwrap(),
    };
    Expr::number(Number::complex(part(re), part(im)).unwrap())
}

#[test]
fn complex_numbers() {
    // Mathematica's FullForm (checked 2026-12-14).
    for (re, im, text) in [
        ("1", "2", "Complex[1, 2]"),
        ("0", "1", "Complex[0, 1]"),
        ("-1", "-2", "Complex[-1, -2]"),
        ("1/2", "-3/2", "Complex[Rational[1, 2], Rational[-3, 2]]"),
        ("1.", "2.", "Complex[1.`, 2.`]"),
        ("0.", "1.", "Complex[0.`, 1.`]"),
        ("1.5*^20", "2.*^-20", "Complex[1.5`*^20, 2.`*^-20]"),
        ("1", "2.`30", "Complex[1, 2.`30.]"),
        ("1.`20", "-2.`30", "Complex[1.`20., -2.`30.]"),
    ] {
        assert_eq!(ff(&complex(re, im)), text, "{re} {im}");
    }
    // A machine part makes both parts machine reals.
    assert_eq!(ff(&complex("1", "2.")), "Complex[1.`, 2.`]");
    // As a head, as Mathematica writes it.
    let x = sym("Global`x");
    assert_eq!(
        ff(&Expr::normal(complex("-1", "-2"), [x])),
        "Complex[-1, -2][x]"
    );
}

#[test]
fn symbols() {
    assert_eq!(ff(&sym("Global`x")), "x");
    assert_eq!(ff(&sym("System`Plus")), "Plus");
    assert_eq!(ff(&sym("TPrint`y")), "TPrint`y");
    // Shadowed by System`Plus, which comes first on the path.
    assert_eq!(ff(&sym("Global`Plus")), "Global`Plus");
    assert_eq!(ff(&sym("Global`αβ")), "αβ");
}

#[test]
fn strings() {
    for (s, text) in [
        ("abc", r#""abc""#),
        ("a\"b\\c", r#""a\"b\\c""#),
        ("\n\t\r\u{8}\u{C}", r#""\n\t\r\b\f""#),
        // Mathematica writes other control characters in octal.
        (
            "\u{0}\u{1}\u{1B}\u{7F}\u{80}\u{9F}",
            r#""\000\001\033\177\200\237""#,
        ),
        ("α é 😀", r#""α é 😀""#),
        ("\u{F522}\u{F74E}", r#""\[Rule]\[ImaginaryI]""#),
        ("\u{F7C1}\u{F7C9}x\u{F7C0}", r#""\!\(x\)""#),
        ("\u{F8FF}\u{F0000}", r#""\:f8ff\|0f0000""#),
        // Unknown named characters, kept as text by the lexer, are written
        // as they came; a known one written as text needs its backslash
        // escaped, or it would read back as the character.
        (r"\[Bullet]", r#""\[Bullet]""#),
        (r"\[Alpha]", r#""\\[Alpha]""#),
        (r"\[Bullet", r#""\\[Bullet""#),
        (r"\\[Bullet]", r#""\\\[Bullet]""#),
        (r"\[]", r#""\[]""#),
    ] {
        assert_eq!(string_text(s), text, "{s:?}");
        let back = parse(text, &Contexts::default()).unwrap();
        assert_eq!(back.as_str(), Some(s), "{text}");
    }
}

#[test]
fn normal_expressions() {
    let x = sym("Global`x");
    let f = sym("Global`f");
    let call = Expr::normal(f.clone(), [x.clone(), num("2")]);
    assert_eq!(ff(&call), "f[x, 2]");
    assert_eq!(ff(&Expr::normal(call.clone(), [])), "f[x, 2][]");
    assert_eq!(ff(&Expr::normal(system::List, [])), "List[]");
    let nested = Expr::normal(Expr::normal(call, [x.clone()]), [Expr::normal(f, [x])]);
    assert_eq!(ff(&nested), "f[x, 2][x][f[x]]");
}

#[test]
fn negative_heads() {
    // Mathematica writes (-1)[x], and -1.5`[x], which reads back as
    // Times[-1, 1.5`[x]]; RT-Math puts both in parentheses.
    let x = sym("Global`x");
    for (head, text) in [
        ("-1", "(-1)[x]"),
        ("-1.5", "(-1.5`)[x]"),
        ("-1.5`30", "(-1.5`30.)[x]"),
        ("1", "1[x]"),
    ] {
        let e = Expr::normal(num(head), [x.clone()]);
        assert_eq!(ff(&e), text);
        assert_eq!(parse(text, &Contexts::default()).unwrap(), e);
    }
    let third = Rational::new(Integer::from(-1), Integer::from(3)).unwrap();
    assert_eq!(
        ff(&Expr::normal(Expr::number(third), [x])),
        "Rational[-1, 3][x]"
    );
}

#[test]
fn deep_expressions_print() {
    // Far deeper than the parser accepts; printing uses no recursion.
    let depth = 100_000;
    let f = sym("Global`f");
    let mut e = sym("Global`x");
    for _ in 0..depth {
        e = Expr::normal(f.clone(), [e]);
    }
    let text = ff(&e);
    assert_eq!(text.len(), 3 * depth + 1);
    let expected = format!("{}x{}", "f[".repeat(depth), "]".repeat(depth));
    assert!(text == expected);
    // A deep head chain too: x[][]...
    let mut e = sym("Global`x");
    for _ in 0..depth {
        e = Expr::normal(e, []);
    }
    assert_eq!(ff(&e).len(), 2 * depth + 1);
}

// --- Round trips -------------------------------------------------------------

/// Symbols in several contexts, including shadowed ones and names that must
/// keep their context.
const NAMES: &[&str] = &[
    "Global`x",
    "Global`y",
    "Global`αβ",
    "Global`x$1",
    "Global`Plus",
    "Global`π",
    "System`Plus",
    "System`List",
    "System`Null",
    "TRound`x",
    "TRound`Sub`z",
];

fn symbol() -> impl Strategy<Value = Expr> {
    proptest::sample::select(NAMES).prop_map(sym)
}

/// Numbers that read back as numbers: not rationals, which `FullForm`
/// writes as the expression `Rational[n, d]`.
fn number() -> impl Strategy<Value = Expr> {
    prop_oneof![
        any::<i64>().prop_map(Expr::from),
        "-?[1-9][0-9]{18,40}".prop_map(|s| num(&s)),
        any::<f64>().prop_filter_map("finite", |x| Real::from_f64(x).map(Expr::number)),
        ("-?[0-9]{1,30}\\.[0-9]{0,30}", 1u32..80).prop_map(|(m, p)| num(&format!("{m}`{p}"))),
    ]
}

/// Strings heavy in characters that need escapes.
fn string() -> impl Strategy<Value = Expr> {
    prop_oneof![
        any::<String>(),
        r#"(\\|\[|\]|"|Alpha|Bullet|[a-z]|\n|\u{0}|\u{F522}|\u{F7C9}|\u{F8FF}|α)*"#,
    ]
    .prop_map(Expr::string)
}

fn expr() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![3 => symbol(), 2 => number(), 1 => string()];
    leaf.prop_recursive(5, 64, 4, |inner| {
        (inner.clone(), proptest::collection::vec(inner, 0..4))
            .prop_map(|(head, args)| Expr::normal(head, args))
    })
}

proptest! {
    #[test]
    fn complex_numbers_read_back_as_expressions(
        re in number(),
        im in number(),
    ) {
        // `Complex[re, im]` reads back as that expression, with the parts of
        // the number, and prints as the same text.
        let (re, im) = (re.as_number().unwrap(), im.as_number().unwrap());
        let z = Number::complex(re.clone(), im.clone()).unwrap();
        prop_assume!(z.is_complex());
        let ctx = Contexts::default();
        let e = Expr::number(z.clone());
        let text = full_form(&e, &ctx).to_string();
        let back = parse(&text, &ctx).map_err(|err| TestCaseError::fail(format!("{text}: {err}")))?;
        let parts = [Expr::number(z.re()), Expr::number(z.im())];
        prop_assert_eq!(&back, &Expr::normal(system::Complex, parts), "{}", text);
        prop_assert_eq!(full_form(&back, &ctx).to_string(), text);
    }

    #[test]
    fn full_form_reads_back(e in expr()) {
        let ctx = Contexts::default();
        let text = full_form(&e, &ctx).to_string();
        let back = parse(&text, &ctx).map_err(|err| TestCaseError::fail(format!("{text}: {err}")))?;
        prop_assert_eq!(&back, &e, "{}", text);
        prop_assert_eq!(full_form(&back, &ctx).to_string(), text);
    }
}
