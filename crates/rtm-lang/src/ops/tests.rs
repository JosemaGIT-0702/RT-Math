// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A test for every row of the operator table. Each expected text is
//! Mathematica's `FullForm` of `ToExpression[src, InputForm, HoldComplete]`
//! (checked 2026-12-09), except in [`DEVIATIONS`].

use super::*;
use crate::{Contexts, full_form, parse};

type Examples = &'static [(&'static str, &'static str)];

/// Examples for each row, as Mathematica reads them.
const EXAMPLES: &[(Op, Form, Examples)] = &[
    (
        Op::Minus,
        Form::Prefix,
        &[
            ("-a", "Times[-1, a]"),
            ("-2", "-2"),
            ("- 2", "-2"),
            ("-2.5", "-2.5`"),
            ("(-2)", "-2"),
            ("-2 a", "Times[-2, a]"),
            ("-2 3", "Times[-2, 3]"),
            ("-2a^2", "Times[-2, Power[a, 2]]"),
            ("-2/3", "Times[-2, Power[3, -1]]"),
            ("-2/3/4", "Times[Times[-2, Power[3, -1]], Power[4, -1]]"),
            ("-2 b/c", "Times[-2, Times[b, Power[c, -1]]]"),
            ("-2^2", "Times[-1, Power[2, 2]]"),
            ("-a^b", "Times[-1, Power[a, b]]"),
            ("-a^-b", "Times[-1, Power[a, Times[-1, b]]]"),
            ("-a.b", "Times[-1, Dot[a, b]]"),
            ("-3!", "Times[-1, Factorial[3]]"),
            ("-(-2)", "Times[-1, -2]"),
            ("- -2", "Times[-1, -2]"),
            ("- -a", "Times[-1, Times[-1, a]]"),
            ("-+a", "Times[-1, Plus[a]]"),
            ("-\na", "Times[-1, a]"),
            ("-a==b", "Equal[Times[-1, a], b]"),
            ("a^-b", "Power[a, Times[-1, b]]"),
            ("a^-2", "Power[a, -2]"),
            ("a^-b c", "Times[Power[a, Times[-1, b]], c]"),
            ("a*-b", "Times[a, Times[-1, b]]"),
            ("a*-2", "Times[a, -2]"),
            ("a/-b c", "Times[Times[a, Power[Times[-1, b], -1]], c]"),
            ("a (-b) c", "Times[a, Times[-1, b], c]"),
            ("a(-2)", "Times[a, -2]"),
            ("a**-b", "NonCommutativeMultiply[a, Times[-1, b]]"),
            ("a<>-b", "StringJoin[a, Times[-1, b]]"),
        ],
    ),
    (
        Op::Plus,
        Form::Prefix,
        &[
            ("+a", "Plus[a]"),
            ("+2", "Plus[2]"),
            ("+a b", "Times[Plus[a], b]"),
            ("+a^b", "Plus[Power[a, b]]"),
            ("+a/b", "Times[Plus[a], Power[b, -1]]"),
            ("+a!", "Plus[Factorial[a]]"),
            ("+-2", "Plus[-2]"),
            ("+-a", "Plus[Times[-1, a]]"),
            ("{+a}", "List[Plus[a]]"),
            ("f[+2]", "f[Plus[2]]"),
            ("a*+b", "Times[a, Plus[b]]"),
            ("a/+b", "Times[a, Power[Plus[b], -1]]"),
            ("a^+b", "Power[a, Plus[b]]"),
            // A term of a sum drops it, unless in parentheses.
            ("+a+b", "Plus[a, b]"),
            ("+a - b", "Plus[a, Times[-1, b]]"),
            ("a + +b", "Plus[a, b]"),
            ("a + +2", "Plus[a, 2]"),
            ("a+b+ +c", "Plus[a, b, c]"),
            ("a + (+b)", "Plus[a, Plus[b]]"),
            ("(+b) + a", "Plus[Plus[b], a]"),
            ("a - +b", "Plus[a, Times[-1, Plus[b]]]"),
            ("a-+2", "Plus[a, Times[-1, Plus[2]]]"),
        ],
    ),
    (
        Op::Bang,
        Form::Prefix,
        &[
            ("!a", "Not[a]"),
            ("!a b", "Not[Times[a, b]]"),
            ("!a!", "Not[Factorial[a]]"),
            ("!a==b", "Not[Equal[a, b]]"),
            ("!a!=b", "Not[Unequal[a, b]]"),
            ("!a&&b", "And[Not[a], b]"),
            ("!a||b", "Or[Not[a], b]"),
            ("a&&!b", "And[a, Not[b]]"),
            ("a==!b", "Equal[a, Not[b]]"),
            ("a^!b", "Power[a, Not[b]]"),
            ("a/!b", "Times[a, Power[Not[b], -1]]"),
            ("a*!b", "Times[a, Not[b]]"),
            ("a<>!b", "StringJoin[a, Not[b]]"),
        ],
    ),
    (Op::BangBang, Form::Prefix, &[("!!a", "Not[Not[a]]")]),
    (
        Op::Bang,
        Form::Postfix,
        &[
            ("a!", "Factorial[a]"),
            ("a!^b", "Power[Factorial[a], b]"),
            ("a^b!", "Power[a, Factorial[b]]"),
            ("2^3!", "Power[2, Factorial[3]]"),
            ("f[a]!", "Factorial[f[a]]"),
            ("a! b", "Times[Factorial[a], b]"),
            ("a !b", "Times[Factorial[a], b]"),
            ("a!b!", "Times[Factorial[a], Factorial[b]]"),
            ("a b!c", "Times[a, Factorial[b], c]"),
            ("a.b!", "Dot[a, Factorial[b]]"),
            ("a!-b", "Plus[Factorial[a], Times[-1, b]]"),
            ("a!!!", "Factorial[Factorial2[a]]"),
        ],
    ),
    (Op::BangBang, Form::Postfix, &[("a!!", "Factorial2[a]")]),
    (
        Op::LessGreater,
        Form::Flat,
        &[
            ("a<>b<>c", "StringJoin[a, b, c]"),
            (r#""a"<>"b"<>c"#, r#"StringJoin["a", "b", c]"#),
            ("a<>(b<>c)", "StringJoin[a, StringJoin[b, c]]"),
            ("a<>b c", "Times[StringJoin[a, b], c]"),
            ("a<>b^c", "Power[StringJoin[a, b], c]"),
            ("a^b<>c", "Power[a, StringJoin[b, c]]"),
        ],
    ),
    (
        Op::Caret,
        Form::Right,
        &[
            ("a^b^c", "Power[a, Power[b, c]]"),
            ("2^3^2", "Power[2, Power[3, 2]]"),
            ("a^b^-c", "Power[a, Power[b, Times[-1, c]]]"),
            ("2^-1", "Power[2, -1]"),
            ("a^b c", "Times[Power[a, b], c]"),
            ("a^2b", "Times[Power[a, 2], b]"),
            ("a^b^c d", "Times[Power[a, Power[b, c]], d]"),
            ("f[a]^2", "Power[f[a], 2]"),
            ("{a}^2", "Power[List[a], 2]"),
        ],
    ),
    (
        Op::StarStar,
        Form::Flat,
        &[
            ("a**b**c", "NonCommutativeMultiply[a, b, c]"),
            ("a**b.c", "Dot[NonCommutativeMultiply[a, b], c]"),
            ("a**b**c.d", "Dot[NonCommutativeMultiply[a, b, c], d]"),
        ],
    ),
    (
        Op::Dot,
        Form::Flat,
        &[
            ("a.b.c", "Dot[a, b, c]"),
            ("a.b c", "Times[Dot[a, b], c]"),
            ("a.b.c d", "Times[Dot[a, b, c], d]"),
            ("a.b^c", "Dot[a, Power[b, c]]"),
            ("a.b-c", "Plus[Dot[a, b], Times[-1, c]]"),
            ("a.(-b)", "Dot[a, Times[-1, b]]"),
        ],
    ),
    (
        Op::Slash,
        Form::Left,
        &[
            ("1/a", "Times[1, Power[a, -1]]"),
            ("a/b/c", "Times[Times[a, Power[b, -1]], Power[c, -1]]"),
            ("1/2/3", "Times[Times[1, Power[2, -1]], Power[3, -1]]"),
            ("a/b c", "Times[Times[a, Power[b, -1]], c]"),
            ("a b/c", "Times[a, Times[b, Power[c, -1]]]"),
            ("a/(b c)", "Times[a, Power[Times[b, c], -1]]"),
            ("a/-b", "Times[a, Power[Times[-1, b], -1]]"),
            ("a/-2", "Times[a, Power[-2, -1]]"),
        ],
    ),
    (
        Op::Star,
        Form::Flat,
        &[
            ("a*b*c", "Times[a, b, c]"),
            ("a b c", "Times[a, b, c]"),
            ("a b c d", "Times[a, b, c, d]"),
            ("a b*c", "Times[a, b, c]"),
            ("a*b c", "Times[a, b, c]"),
            ("a 2", "Times[a, 2]"),
            ("2 3", "Times[2, 3]"),
            ("(a+b) c", "Times[Plus[a, b], c]"),
            ("a (b) [c]", "Times[a, b[c]]"),
            ("{a}{b}", "Times[List[a], List[b]]"),
            (r#""s" a"#, r#"Times["s", a]"#),
            ("a*\nb", "Times[a, b]"),
            ("(a\nb)", "Times[a, b]"),
        ],
    ),
    (
        Op::Plus,
        Form::Flat,
        &[
            ("a+b+c", "Plus[a, b, c]"),
            ("(a+b)+c", "Plus[Plus[a, b], c]"),
            ("a + b - c d", "Plus[a, b, Times[-1, c, d]]"),
            ("a +\nb", "Plus[a, b]"),
            ("(a\n+b)", "Plus[a, b]"),
            ("a+(-1)", "Plus[a, -1]"),
        ],
    ),
    (
        Op::Minus,
        Form::Flat,
        &[
            ("a-b", "Plus[a, Times[-1, b]]"),
            ("a-b-c", "Plus[a, Times[-1, b], Times[-1, c]]"),
            ("a-b+c", "Plus[a, Times[-1, b], c]"),
            ("-a-b", "Plus[Times[-1, a], Times[-1, b]]"),
            ("a - 2", "Plus[a, -2]"),
            ("2 -1", "Plus[2, -1]"),
            ("1-2-3", "Plus[1, -2, -3]"),
            ("-1-2", "Plus[-1, -2]"),
            ("a - b c", "Plus[a, Times[-1, b, c]]"),
            ("a - x 2", "Plus[a, Times[-1, x, 2]]"),
            ("-a - b c", "Plus[Times[-1, a], Times[-1, b, c]]"),
            ("a + -b", "Plus[a, Times[-1, b]]"),
            ("a+-b", "Plus[a, Times[-1, b]]"),
            ("a + -2 b", "Plus[a, Times[-2, b]]"),
            ("a - -b", "Plus[a, Times[-1, Times[-1, b]]]"),
            ("a - - b", "Plus[a, Times[-1, Times[-1, b]]]"),
            ("a - -2", "Plus[a, Times[-1, -2]]"),
            ("a - 2^2", "Plus[a, Times[-1, Power[2, 2]]]"),
            ("a - (2 b)", "Plus[a, Times[-1, Times[2, b]]]"),
            ("(a\n-b)", "Plus[a, Times[-1, b]]"),
        ],
    ),
    (
        Op::EqualEqual,
        Form::Chain,
        &[
            ("a==b", "Equal[a, b]"),
            ("a==b==c", "Equal[a, b, c]"),
            ("a==b<c", "Inequality[a, Equal, b, Less, c]"),
            ("a+b==c+d", "Equal[Plus[a, b], Plus[c, d]]"),
            ("a b==c", "Equal[Times[a, b], c]"),
            ("a ==\nb", "Equal[a, b]"),
        ],
    ),
    (
        Op::BangEqual,
        Form::Chain,
        &[
            ("a!=b", "Unequal[a, b]"),
            ("a!=b!=c", "Unequal[a, b, c]"),
            ("a!=b==c", "Inequality[a, Unequal, b, Equal, c]"),
        ],
    ),
    (
        Op::Less,
        Form::Chain,
        &[
            ("a<b", "Less[a, b]"),
            ("a<b<c", "Less[a, b, c]"),
            ("a<b>c", "Inequality[a, Less, b, Greater, c]"),
            ("a < b == c", "Inequality[a, Less, b, Equal, c]"),
        ],
    ),
    (
        Op::LessEqual,
        Form::Chain,
        &[("a<b<=c", "Inequality[a, Less, b, LessEqual, c]")],
    ),
    (
        Op::Greater,
        Form::Chain,
        &[("a > b > c", "Greater[a, b, c]")],
    ),
    (
        Op::GreaterEqual,
        Form::Chain,
        &[("a>b>=c", "Inequality[a, Greater, b, GreaterEqual, c]")],
    ),
    (
        Op::EqualEqualEqual,
        Form::Flat,
        &[
            ("a===b===c", "SameQ[a, b, c]"),
            ("a===b===c===d", "SameQ[a, b, c, d]"),
            ("a===b==c", "SameQ[a, Equal[b, c]]"),
            ("a==b===c", "SameQ[Equal[a, b], c]"),
            ("a==b===c==d", "SameQ[Equal[a, b], Equal[c, d]]"),
            ("a<b===c<d", "SameQ[Less[a, b], Less[c, d]]"),
        ],
    ),
    (
        Op::EqualBangEqual,
        Form::Flat,
        &[
            ("a=!=b=!=c", "UnsameQ[a, b, c]"),
            ("a===b=!=c", "UnsameQ[SameQ[a, b], c]"),
        ],
    ),
    (
        Op::AmpAmp,
        Form::Flat,
        &[
            ("a&&b&&c", "And[a, b, c]"),
            ("(a&&b)&&c", "And[And[a, b], c]"),
            ("a==b&&c", "And[Equal[a, b], c]"),
            ("a&&\n\n b", "And[a, b]"),
        ],
    ),
    (
        Op::BarBar,
        Form::Flat,
        &[
            ("a||b||c", "Or[a, b, c]"),
            ("a||b&&c", "Or[a, And[b, c]]"),
            ("a&&b||c", "Or[And[a, b], c]"),
            ("a&&b&&c||d", "Or[And[a, b, c], d]"),
            ("a&&b||c&&d", "Or[And[a, b], And[c, d]]"),
            ("a&&!b||c", "Or[And[a, Not[b]], c]"),
            ("a ||\nb", "Or[a, b]"),
        ],
    ),
];

/// Where RT-Math reads differently from Mathematica, on purpose: the text,
/// RT-Math's reading, and Mathematica's.
const DEVIATIONS: &[(&str, &str, &str)] = &[
    // Deviation 12: the sign goes to the first factor of the term, the same
    // way after a prefix and a binary minus.
    ("-a b", "Times[-1, a, b]", "Times[Times[-1, a], b]"),
    (
        "-a.b c",
        "Times[-1, Dot[a, b], c]",
        "Times[Times[-1, Dot[a, b]], c]",
    ),
    (
        "-x/2",
        "Times[-1, x, Power[2, -1]]",
        "Times[Times[-1, x], Power[2, -1]]",
    ),
    (
        "-a/b/c",
        "Times[Times[-1, a, Power[b, -1]], Power[c, -1]]",
        "Times[Times[Times[-1, a], Power[b, -1]], Power[c, -1]]",
    ),
    (
        "-a b/c",
        "Times[-1, a, Times[b, Power[c, -1]]]",
        "Times[Times[-1, a], Times[b, Power[c, -1]]]",
    ),
    (
        "a - 2 b",
        "Plus[a, Times[-2, b]]",
        "Plus[a, Times[-1, 2, b]]",
    ),
    (
        "a -2 b",
        "Plus[a, Times[-2, b]]",
        "Plus[a, Times[-1, 2, b]]",
    ),
    (
        "a - 2.5 b",
        "Plus[a, Times[-2.5`, b]]",
        "Plus[a, Times[-1, 2.5`, b]]",
    ),
    (
        "x - 2 y z",
        "Plus[x, Times[-2, y, z]]",
        "Plus[x, Times[-1, 2, y, z]]",
    ),
    (
        "a-2b^2",
        "Plus[a, Times[-2, Power[b, 2]]]",
        "Plus[a, Times[-1, 2, Power[b, 2]]]",
    ),
    (
        "a - 2/3",
        "Plus[a, Times[-2, Power[3, -1]]]",
        "Plus[a, Times[-1, Times[2, Power[3, -1]]]]",
    ),
    (
        "a - x/2",
        "Plus[a, Times[-1, x, Power[2, -1]]]",
        "Plus[a, Times[-1, Times[x, Power[2, -1]]]]",
    ),
    (
        "a - 2 b/c",
        "Plus[a, Times[-2, Times[b, Power[c, -1]]]]",
        "Plus[a, Times[-1, 2, Times[b, Power[c, -1]]]]",
    ),
    // Deviation 12, decided 2026-12-09: parentheses always keep the sign out.
    ("-(2)", "Times[-1, 2]", "-2"),
    // Mathematica rejects a prefix operator right after `.`.
    ("a.-b", "Dot[a, Times[-1, b]]", "(an error)"),
];

fn ff(src: &str) -> String {
    let ctx = Contexts::default();
    let expr = parse(src, &ctx).unwrap_or_else(|e| panic!("{src:?}: {e}"));
    full_form(&expr, &ctx).to_string()
}

#[test]
fn every_row_reads_as_in_mathematica() {
    for &(_, _, examples) in EXAMPLES {
        for &(src, expected) in examples {
            assert_eq!(ff(src), expected, "{src:?}");
        }
    }
}

#[test]
fn deviations() {
    for &(src, expected, mathematica) in DEVIATIONS {
        assert_ne!(expected, mathematica);
        assert_eq!(ff(src), expected, "{src:?}");
    }
}

#[test]
fn every_row_has_examples() {
    let rows = PREFIX.iter().chain(INFIX);
    for row in rows.clone() {
        let found = EXAMPLES
            .iter()
            .any(|&(op, form, _)| (op, form) == (row.op, row.form));
        assert!(found, "no examples for {:?} {:?}", row.op, row.form);
    }
    for &(op, form, examples) in EXAMPLES {
        assert!(
            rows.clone().any(|row| (row.op, row.form) == (op, form)),
            "{op:?} {form:?}"
        );
        assert!(!examples.is_empty());
    }
}

#[test]
fn table_is_consistent() {
    // Each token has at most one prefix and one infix meaning, and the
    // infix rows run from most to least tightly binding.
    for table in [PREFIX, INFIX] {
        for (i, row) in table.iter().enumerate() {
            assert!(
                table[i + 1..].iter().all(|other| other.op != row.op),
                "{:?}",
                row.op
            );
        }
    }
    assert!(INFIX.windows(2).all(|w| w[0].power >= w[1].power));
    assert!(PREFIX.iter().all(|row| row.form == Form::Prefix));
    assert!(
        INFIX
            .iter()
            .all(|row| row.form != Form::Prefix && row.power < CALL)
    );
}

mod properties {
    use proptest::prelude::*;

    use super::*;

    /// A factor of a term: atoms, powers, calls and parenthesized sums.
    fn factor() -> impl Strategy<Value = String> {
        proptest::sample::select(&[
            "x", "y", "2", "3.5", "0", "f[x]", "x^2", "2^x", "x!", "(a + b)", "(2)", "(-2)", "{1}",
            "a.b", "\"s\"",
        ])
        .prop_map(String::from)
    }

    /// A product or quotient of factors, written as text.
    fn term() -> impl Strategy<Value = String> {
        (
            factor(),
            proptest::collection::vec(
                (prop_oneof![Just(" "), Just(" * "), Just(" / ")], factor()),
                0..4,
            ),
        )
            .prop_map(|(first, rest)| {
                let mut text = first;
                for (op, factor) in rest {
                    text.push_str(op);
                    text.push_str(&factor);
                }
                text
            })
    }

    proptest! {
        /// Deviation 12: a minus gives the same term after an operand, at
        /// the start, and after a `+`.
        #[test]
        fn minus_gives_the_same_term(t in term()) {
            let ctx = Contexts::default();
            let read = |src: String| parse(&src, &ctx).unwrap_or_else(|e| panic!("{src}: {e}"));
            let alone = read(format!("-{t}"));
            let after = read(format!("c - {t}"));
            let after_plus = read(format!("c + -{t}"));
            prop_assert_eq!(&after.args()[1], &alone);
            prop_assert_eq!(&after_plus.args()[1], &alone);
        }
    }
}
