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
    (
        Op::Question,
        Form::Left,
        &[
            ("x_?f", "PatternTest[Pattern[x, Blank[]], f]"),
            ("_?f", "PatternTest[Blank[], f]"),
            (
                "x_?f[#]&",
                "Function[PatternTest[Pattern[x, Blank[]], f][Slot[1]]]",
            ),
            (
                "x_?(f[#]&)",
                "PatternTest[Pattern[x, Blank[]], Function[f[Slot[1]]]]",
            ),
            ("x_?f:d", "PatternTest[Pattern[x, Blank[]], Pattern[f, d]]"),
            ("a^b?c", "Power[a, PatternTest[b, c]]"),
            ("a?b^c", "Power[PatternTest[a, b], c]"),
            ("-a?b", "Times[-1, PatternTest[a, b]]"),
            ("a?b[c]", "PatternTest[a, b][c]"),
            ("a?-b", "PatternTest[a, Times[-1, b]]"),
            ("a?b!", "Factorial[PatternTest[a, b]]"),
            ("f[x]?g", "PatternTest[f[x], g]"),
            ("a b?c", "Times[a, PatternTest[b, c]]"),
            ("a?b[c]?d", "PatternTest[PatternTest[a, b][c], d]"),
            ("a?b..", "Repeated[PatternTest[a, b]]"),
            ("a?b|c", "Alternatives[PatternTest[a, b], c]"),
        ],
    ),
    (
        Op::AtStar,
        Form::Flat,
        &[
            ("f@*g@*h", "Composition[f, g, h]"),
            ("f@*g@x", "Composition[f, g][x]"),
            ("f@*g[x]", "Composition[f, g[x]]"),
            ("f@*g/*h", "RightComposition[Composition[f, g], h]"),
        ],
    ),
    (
        Op::SlashStar,
        Form::Flat,
        &[
            ("f/*g/*h", "RightComposition[f, g, h]"),
            ("f/*g@*h", "RightComposition[f, Composition[g, h]]"),
        ],
    ),
    (
        Op::At,
        Form::Right,
        &[
            ("f@x", "f[x]"),
            ("f@g@x", "f[g[x]]"),
            ("f@x+y", "Plus[f[x], y]"),
            ("f@x^2", "Power[f[x], 2]"),
            ("f@x[y]", "f[x[y]]"),
            ("-f@x", "Times[-1, f[x]]"),
            ("f@x!", "Factorial[f[x]]"),
            ("f@x@*g", "f[Composition[x, g]]"),
            ("#&@x", "Function[Slot[1]][x]"),
            ("f@#&", "Function[f[Slot[1]]]"),
        ],
    ),
    (
        Op::SlashAt,
        Form::Right,
        &[
            ("f/@g/@l", "Map[f, Map[g, l]]"),
            ("f@x/@y", "Map[f[x], y]"),
            ("f/@x@y", "Map[f, x[y]]"),
            ("#&/@l", "Map[Function[Slot[1]], l]"),
            ("f/@#&", "Function[Map[f, Slot[1]]]"),
        ],
    ),
    (Op::SlashSlashAt, Form::Right, &[("f//@l", "MapAll[f, l]")]),
    (
        Op::AtAt,
        Form::Right,
        &[
            ("f@@l", "Apply[f, l]"),
            ("f@@g@@l", "Apply[f, Apply[g, l]]"),
        ],
    ),
    (Op::AtAtAt, Form::Right, &[("f@@@l", "MapApply[f, l]")]),
    (
        Op::DotDot,
        Form::Postfix,
        &[
            ("a..", "Repeated[a]"),
            ("_...", "Repeated[Optional[Blank[]]]"),
            ("a.. b", "Times[Repeated[a], b]"),
            ("{a..}", "List[Repeated[a]]"),
            ("a..|b", "Alternatives[Repeated[a], b]"),
            ("a|b|c..", "Alternatives[a, b, Repeated[c]]"),
            ("a..->b", "Rule[Repeated[a], b]"),
            ("x:a..", "Pattern[x, Repeated[a]]"),
            ("x_:a..", "Optional[Pattern[x, Blank[]], Repeated[a]]"),
        ],
    ),
    (Op::DotDotDot, Form::Postfix, &[("a...", "RepeatedNull[a]")]),
    (
        Op::Bar,
        Form::Flat,
        &[
            ("a|b|c", "Alternatives[a, b, c]"),
            ("a|b->c", "Rule[Alternatives[a, b], c]"),
            ("a->b|c", "Rule[a, Alternatives[b, c]]"),
            ("a|b..", "Alternatives[a, Repeated[b]]"),
            ("x:a|b", "Pattern[x, Alternatives[a, b]]"),
            ("a|b/;c", "Condition[Alternatives[a, b], c]"),
            ("a/;b|c", "Condition[a, Alternatives[b, c]]"),
        ],
    ),
    (
        Op::TildeTilde,
        Form::Flat,
        &[
            ("a~~b~~c", "StringExpression[a, b, c]"),
            ("a~~b|c", "StringExpression[a, Alternatives[b, c]]"),
            ("a|b~~c", "StringExpression[Alternatives[a, b], c]"),
            ("a~~b->c", "Rule[StringExpression[a, b], c]"),
            ("a~~b/;c", "Condition[StringExpression[a, b], c]"),
            ("a:b~~c", "StringExpression[Pattern[a, b], c]"),
            (
                "x_~~y_",
                "StringExpression[Pattern[x, Blank[]], Pattern[y, Blank[]]]",
            ),
        ],
    ),
    (
        Op::SlashSemi,
        Form::Left,
        &[
            ("x_ /; x>0", "Condition[Pattern[x, Blank[]], Greater[x, 0]]"),
            (
                "f[x_/;x>0]",
                "f[Condition[Pattern[x, Blank[]], Greater[x, 0]]]",
            ),
            ("a/;b/;c", "Condition[Condition[a, b], c]"),
            ("a->b/;c", "Rule[a, Condition[b, c]]"),
            ("a/;b->c", "Rule[Condition[a, b], c]"),
            ("a:>b/;c", "RuleDelayed[a, Condition[b, c]]"),
            ("x:a/;c", "Condition[Pattern[x, a], c]"),
            (
                "f[x_]/;x>0:=x",
                "SetDelayed[Condition[f[Pattern[x, Blank[]]], Greater[x, 0]], x]",
            ),
            ("a/;b:=c", "SetDelayed[Condition[a, b], c]"),
            ("a:=b/;c", "SetDelayed[a, Condition[b, c]]"),
            ("a//f/;c", "Condition[f, c][a]"),
            ("a/;b//f", "f[Condition[a, b]]"),
        ],
    ),
    (
        Op::MinusGreater,
        Form::Right,
        &[
            ("a->b", "Rule[a, b]"),
            ("a->b->c", "Rule[a, Rule[b, c]]"),
            ("a->b:>c", "Rule[a, RuleDelayed[b, c]]"),
            ("x:a->b", "Rule[Pattern[x, a], b]"),
            ("a->x:b", "Rule[a, Pattern[x, b]]"),
            ("x:a->y:b", "Rule[Pattern[x, a], Pattern[y, b]]"),
            ("x_:a->b", "Rule[Optional[Pattern[x, Blank[]], a], b]"),
            ("a:b:c->d", "Rule[Optional[Pattern[a, b], c], d]"),
            ("a->#&", "Function[Rule[a, Slot[1]]]"),
        ],
    ),
    (Op::Rule, Form::Right, &[(r"a\[Rule]b", "Rule[a, b]")]),
    (
        Op::ColonGreater,
        Form::Right,
        &[
            ("a:>b:>c", "RuleDelayed[a, RuleDelayed[b, c]]"),
            ("a:>b->c", "RuleDelayed[a, Rule[b, c]]"),
        ],
    ),
    (
        Op::RuleDelayed,
        Form::Right,
        &[(r"a\[RuleDelayed]b", "RuleDelayed[a, b]")],
    ),
    (
        Op::SlashDot,
        Form::Left,
        &[
            ("a/.b/.c", "ReplaceAll[ReplaceAll[a, b], c]"),
            ("a/.b->c", "ReplaceAll[a, Rule[b, c]]"),
            ("a->b/.c", "ReplaceAll[Rule[a, b], c]"),
            ("a=b/.c", "Set[a, ReplaceAll[b, c]]"),
        ],
    ),
    (
        Op::SlashSlashDot,
        Form::Left,
        &[
            ("a//.b//.c", "ReplaceRepeated[ReplaceRepeated[a, b], c]"),
            ("a/.b//.c", "ReplaceRepeated[ReplaceAll[a, b], c]"),
        ],
    ),
    (
        Op::PlusEqual,
        Form::Right,
        &[
            ("a+=b", "AddTo[a, b]"),
            ("a+=b+=c", "AddTo[a, AddTo[b, c]]"),
            ("a+=b=c", "Set[AddTo[a, b], c]"),
            ("a=b+=c", "Set[a, AddTo[b, c]]"),
            ("a+=b->c", "AddTo[a, Rule[b, c]]"),
            ("a->b+=c", "AddTo[Rule[a, b], c]"),
            ("a+=b&", "Function[AddTo[a, b]]"),
        ],
    ),
    (
        Op::MinusEqual,
        Form::Right,
        &[("a-=b", "SubtractFrom[a, b]")],
    ),
    (Op::StarEqual, Form::Right, &[("a*=b", "TimesBy[a, b]")]),
    (Op::SlashEqual, Form::Right, &[("a/=b", "DivideBy[a, b]")]),
    (
        Op::SlashSlashEqual,
        Form::Right,
        &[("a//=f", "ApplyTo[a, f]")],
    ),
    (
        Op::Amp,
        Form::Postfix,
        &[
            ("#^2&", "Function[Power[Slot[1], 2]]"),
            ("#1+#2&", "Function[Plus[Slot[1], Slot[2]]]"),
            ("#0&", "Function[Slot[0]]"),
            ("#&[x]", "Function[Slot[1]][x]"),
            ("a+b&[1]", "Function[Plus[a, b]][1]"),
            ("a=b&", "Set[a, Function[b]]"),
            ("x=#&", "Set[x, Function[Slot[1]]]"),
            ("a&&b&", "Function[And[a, b]]"),
            ("a&b", "Times[Function[a], b]"),
        ],
    ),
    (
        Op::SlashSlash,
        Form::Left,
        &[
            ("a//f", "f[a]"),
            ("a//f//g", "g[f[a]]"),
            ("a+b//f", "f[Plus[a, b]]"),
            ("x=a//f", "Set[x, f[a]]"),
            ("a//f&", "Function[f][a]"),
            ("a//f@b", "f[b][a]"),
            ("a//x=b", "Set[x[a], b]"),
            ("a->b//f", "f[Rule[a, b]]"),
            ("a//f->b", "Rule[f, b][a]"),
            ("a&//f", "f[Function[a]]"),
            ("#&//f", "f[Function[Slot[1]]]"),
        ],
    ),
    (
        Op::Equal,
        Form::Right,
        &[
            ("a=b=c", "Set[a, Set[b, c]]"),
            ("a=b:=c", "Set[a, SetDelayed[b, c]]"),
            ("a=b->c", "Set[a, Rule[b, c]]"),
            ("a->b=c", "Set[Rule[a, b], c]"),
        ],
    ),
    (
        Op::ColonEqual,
        Form::Right,
        &[
            ("f[x_]:=x", "SetDelayed[f[Pattern[x, Blank[]]], x]"),
            ("a:=b=c", "SetDelayed[a, Set[b, c]]"),
        ],
    ),
    (
        Op::CaretEqual,
        Form::Right,
        &[
            ("a^=b", "UpSet[a, b]"),
            ("a^=b^=c", "UpSet[a, UpSet[b, c]]"),
        ],
    ),
    (
        Op::CaretColonEqual,
        Form::Right,
        &[("a^:=b", "UpSetDelayed[a, b]")],
    ),
    (
        Op::EqualDot,
        Form::Postfix,
        &[
            ("a=.", "Unset[a]"),
            ("f[x]=.", "Unset[f[x]]"),
            ("a+b=.", "Unset[Plus[a, b]]"),
            ("a=b=.", "Set[a, Unset[b]]"),
        ],
    ),
    (
        Op::SlashColon,
        Form::Left,
        &[
            ("f/:g[f]=x", "TagSet[f, g[f], x]"),
            ("f/:g[f]:=x", "TagSetDelayed[f, g[f], x]"),
            ("f/:g[f]=.", "TagUnset[f, g[f]]"),
            ("a/:b=c=d", "TagSet[a, b, Set[c, d]]"),
            ("x=f/:g=h", "Set[x, TagSet[f, g, h]]"),
            ("a/:b+c=d", "TagSet[a, Plus[b, c], d]"),
        ],
    ),
    (
        Op::BarMinusGreater,
        Form::Right,
        &[
            ("x|->x^2", "Function[x, Power[x, 2]]"),
            ("{x,y}|->x+y", "Function[List[x, y], Plus[x, y]]"),
            ("x|->y|->z", "Function[x, Function[y, z]]"),
            ("a->x|->y", "Function[Rule[a, x], y]"),
            ("x|->a->b", "Function[x, Rule[a, b]]"),
            ("x|->a&", "Function[x, Function[a]]"),
            ("x|->a=b", "Function[x, Set[a, b]]"),
            ("x|->a:=b", "Function[x, SetDelayed[a, b]]"),
            ("x|->a+=b", "Function[x, AddTo[a, b]]"),
            ("x|->a//f", "Function[x, f[a]]"),
            ("x|->a/.b", "Function[x, ReplaceAll[a, b]]"),
            ("a=x|->b", "Set[a, Function[x, b]]"),
            ("a:=x|->b", "SetDelayed[a, Function[x, b]]"),
            ("a/.x|->y", "Function[ReplaceAll[a, x], y]"),
            ("a//.x|->y", "Function[ReplaceRepeated[a, x], y]"),
            ("a+=x|->y", "Function[AddTo[a, x], y]"),
            ("a//x|->y", "Function[x[a], y]"),
            ("a&&x|->y", "Function[And[a, x], y]"),
            ("a/;x|->y", "Function[Condition[a, x], y]"),
            ("a:>x|->y", "Function[RuleDelayed[a, x], y]"),
            ("x_|->y", "Function[Pattern[x, Blank[]], y]"),
            ("a|x|->y", "Function[Alternatives[a, x], y]"),
            ("a~~x|->y", "Function[StringExpression[a, x], y]"),
        ],
    ),
    (
        Op::PlusPlus,
        Form::Prefix,
        &[
            ("++a", "PreIncrement[a]"),
            ("++a++", "PreIncrement[Increment[a]]"),
            ("a+ ++b", "Plus[a, PreIncrement[b]]"),
        ],
    ),
    (
        Op::MinusMinus,
        Form::Prefix,
        &[("--a", "PreDecrement[a]"), ("--2", "PreDecrement[2]")],
    ),
    (
        Op::LessLess,
        Form::Prefix,
        &[
            ("<<abc", r#"Get["abc"]"#),
            ("<<abc`", r#"Get["abc`"]"#),
            ("<< abc`def`", r#"Get["abc`def`"]"#),
            (r#"<<"a b.m""#, r#"Get["a b.m"]"#),
            ("<<a/b.m", r#"Get["a/b.m"]"#),
            ("<<~/x.m", r#"Get["~/x.m"]"#),
            (r"<<C:\\x.m", r#"Get["C:\\\\x.m"]"#),
            ("<<a-b.m", r#"Get["a-b.m"]"#),
            ("<<a:b", r#"Get["a:b"]"#),
            ("<<a*b", r#"Get["a*b"]"#),
            ("<<a[b]", r#"Get["a[b]"]"#),
            ("<<a$b", r#"Get["a$b"]"#),
            ("<<a!b", r#"Get["a!b"]"#),
            ("<<a?b", r#"Get["a?b"]"#),
            ("<<a//f", r#"Get["a//f"]"#),
            ("<<a.m;b", r#"CompoundExpression[Get["a.m"], b]"#),
            ("f[<<a.m]", r#"f[Get["a.m"]]"#),
            ("<<a.m b", r#"Times[Get["a.m"], b]"#),
            ("f@<<a", r#"f[Get["a"]]"#),
            ("a<<b", r#"Times[a, Get["b"]]"#),
        ],
    ),
    (
        Op::SemiSemi,
        Form::Prefix,
        &[
            (";;", "Span[1, All]"),
            (";;b", "Span[1, b]"),
            (";;;;2", "Span[1, All, 2]"),
            (";; ;;2", "Span[1, All, 2]"),
            (";; ;;", "Times[Span[1, All], Span[1, All]]"),
            (";;;;", "Times[Span[1, All], Span[1, All]]"),
            ("a[[;;,1]]", "Part[a, Span[1, All], 1]"),
        ],
    ),
    (
        Op::ColonColon,
        Form::Flat,
        &[
            ("f::usage", r#"MessageName[f, "usage"]"#),
            ("f::tag::en", r#"MessageName[f, "tag", "en"]"#),
            (r#"f::"tag""#, r#"MessageName[f, "tag"]"#),
            ("f::tag[x]", r#"MessageName[f, "tag"][x]"#),
            ("a+f::t", r#"Plus[a, MessageName[f, "t"]]"#),
            ("f::t^2", r#"Power[MessageName[f, "t"], 2]"#),
            ("f@x::t", r#"f[MessageName[x, "t"]]"#),
        ],
    ),
    (
        Op::PlusPlus,
        Form::Postfix,
        &[
            ("a++", "Increment[a]"),
            ("a+++b", "Plus[Increment[a], b]"),
            ("a++ +b", "Plus[Increment[a], b]"),
            ("a ++b", "Times[Increment[a], b]"),
            ("a++b", "Times[Increment[a], b]"),
            ("-a++", "Times[-1, Increment[a]]"),
            ("a++^2", "Power[Increment[a], 2]"),
            ("a++[x]", "Increment[a][x]"),
            ("f@x++", "f[Increment[x]]"),
            ("a^x++", "Power[a, Increment[x]]"),
        ],
    ),
    (
        Op::MinusMinus,
        Form::Postfix,
        &[
            ("a--", "Decrement[a]"),
            ("a--b", "Times[Decrement[a], b]"),
            ("a---b", "Plus[Decrement[a], Times[-1, b]]"),
        ],
    ),
    (
        Op::Tilde,
        Form::Left,
        &[
            ("a~f~b", "f[a, b]"),
            ("a~f~b~g~c", "g[f[a, b], c]"),
            ("a~f[x]~b", "f[x][a, b]"),
            ("a+b~f~c", "Plus[a, f[b, c]]"),
            ("a~f~b+c", "Plus[f[a, b], c]"),
            ("a^b~f~c", "Power[a, f[b, c]]"),
            ("x'~f~y", "f[Derivative[1][x], y]"),
        ],
    ),
    (
        Op::Quote,
        Form::Postfix,
        &[
            ("f'", "Derivative[1][f]"),
            ("f''", "Derivative[2][f]"),
            ("f'''", "Derivative[3][f]"),
            ("f' '", "Derivative[2][f]"),
            ("(f')'", "Derivative[1][Derivative[1][f]]"),
            ("f'[x]", "Derivative[1][f][x]"),
            ("f''[x]", "Derivative[2][f][x]"),
            ("-f'", "Times[-1, Derivative[1][f]]"),
            ("f'^2", "Power[Derivative[1][f], 2]"),
            ("f[x]'", "Derivative[1][f[x]]"),
            ("a[[1]]'", "Derivative[1][Part[a, 1]]"),
            ("f@x'", "Derivative[1][f[x]]"),
            ("f@x'[y]", "Derivative[1][f[x]][y]"),
            ("f@x''", "Derivative[2][f[x]]"),
            ("f/@x'", "Derivative[1][Map[f, x]]"),
            ("f/@x'[y]", "Derivative[1][Map[f, x]][y]"),
            ("a~f~x'", "Derivative[1][f[a, x]]"),
            ("x'/@y", "Map[Derivative[1][x], y]"),
            ("a^x'", "Power[a, Derivative[1][x]]"),
            ("a.x'", "Dot[a, Derivative[1][x]]"),
            ("x'.y", "Dot[Derivative[1][x], y]"),
            ("a<>x'", "StringJoin[a, Derivative[1][x]]"),
            ("x'!", "Factorial[Derivative[1][x]]"),
            ("x!'", "Derivative[1][Factorial[x]]"),
            ("x''!", "Factorial[Derivative[2][x]]"),
            ("-x'", "Times[-1, Derivative[1][x]]"),
        ],
    ),
    (
        Op::SemiSemi,
        Form::Left,
        &[
            ("a;;b", "Span[a, b]"),
            ("a ;; b", "Span[a, b]"),
            ("a;;", "Span[a, All]"),
            ("a;;b;;c", "Span[a, b, c]"),
            ("a;;b ;;c", "Span[a, b, c]"),
            ("a;;;;c", "Span[a, All, c]"),
            ("a;; ;;c", "Span[a, All, c]"),
            ("a;;;; c", "Span[a, All, c]"),
            ("a;;b;;", "Times[Span[a, b], Span[1, All]]"),
            ("a;;b;;c;;d", "Times[Span[a, b, c], Span[1, d]]"),
            ("a;;-1", "Span[a, -1]"),
            ("a;; -1", "Span[a, -1]"),
            ("a;;b c;;d", "Span[a, Times[b, c], d]"),
            ("a+b;;c", "Span[Plus[a, b], c]"),
            ("a;;b==c", "Equal[Span[a, b], c]"),
            ("{1;;2}", "List[Span[1, 2]]"),
            ("{a;;\nb}", "List[Span[a, b]]"),
            ("a[[2;;]]", "Part[a, Span[2, All]]"),
        ],
    ),
    (
        Op::Element,
        Form::Flat,
        &[
            (r"a\[Element]b", "Element[a, b]"),
            ("a∈b∈c", "Element[a, b, c]"),
            (r"a+b\[Element]c", "Element[Plus[a, b], c]"),
            (r"a==b\[Element]c", "Element[Equal[a, b], c]"),
            (r"a\[Element]b==c", "Element[a, Equal[b, c]]"),
            (r"a\[Element]b&&c", "And[Element[a, b], c]"),
            (r"!a\[Element]b", "Not[Element[a, b]]"),
            (r"a\[Element]b===c", "Element[a, SameQ[b, c]]"),
            (r"a===b\[Element]c", "Element[SameQ[a, b], c]"),
        ],
    ),
    (
        Op::LessMinusGreater,
        Form::Right,
        &[
            ("a<->b", "TwoWayRule[a, b]"),
            ("a<->b<->c", "TwoWayRule[a, TwoWayRule[b, c]]"),
            ("a->b<->c", "Rule[a, TwoWayRule[b, c]]"),
            ("a<->b->c", "Rule[TwoWayRule[a, b], c]"),
            ("a<->b/.c", "ReplaceAll[TwoWayRule[a, b], c]"),
        ],
    ),
    (
        Op::GreaterGreater,
        Form::Left,
        &[
            ("a>>b.m", r#"Put[a, "b.m"]"#),
            (r#"a>>"x.m""#, r#"Put[a, "x.m"]"#),
            ("a>> b", r#"Put[a, "b"]"#),
            ("a>>b c", r#"Times[Put[a, "b"], c]"#),
            ("a=b>>c", r#"Put[Set[a, b], "c"]"#),
            ("a>>b;c", r#"CompoundExpression[Put[a, "b"], c]"#),
            ("a+b>>c", r#"Put[Plus[a, b], "c"]"#),
        ],
    ),
    (
        Op::GreaterGreaterGreater,
        Form::Left,
        &[("a>>>b.m", r#"PutAppend[a, "b.m"]"#)],
    ),
    (
        Op::Semi,
        Form::Flat,
        &[
            ("a;b", "CompoundExpression[a, b]"),
            ("a;", "CompoundExpression[a, Null]"),
            ("a;b;", "CompoundExpression[a, b, Null]"),
            ("a;b;c", "CompoundExpression[a, b, c]"),
            ("(a;b);c", "CompoundExpression[CompoundExpression[a, b], c]"),
            ("a=b;c", "CompoundExpression[Set[a, b], c]"),
            ("a;b=c", "CompoundExpression[a, Set[b, c]]"),
            ("a&;b", "CompoundExpression[Function[a], b]"),
            ("a;;b;c", "CompoundExpression[Span[a, b], c]"),
            ("a;;;b", "CompoundExpression[Span[a, All], b]"),
            ("f[a;b]", "f[CompoundExpression[a, b]]"),
            ("f[a;,b]", "f[CompoundExpression[a, Null], b]"),
            ("x|->a;b", "CompoundExpression[Function[x, a], b]"),
        ],
    ),
    // Checked against Mathematica's 2D form (a `∂` with a subscript box),
    // which has no linear text form there.
    (
        Op::PartialD,
        Form::Prefix,
        &[
            ("∂_x f", "D[f, x]"),
            (r"\[PartialD]_x f", "D[f, x]"),
            ("∂_x f^2", "D[Power[f, 2], x]"),
            ("∂_x f + g", "Plus[D[f, x], g]"),
            ("∂_x f.g", "Dot[D[f, x], g]"),
            ("∂_x f/g", "Times[D[f, x], Power[g, -1]]"),
            ("∂_x f**g", "NonCommutativeMultiply[D[f, x], g]"),
            ("a ∂_x f", "Times[a, D[f, x]]"),
            ("-∂_x f", "Times[-1, D[f, x]]"),
            ("x^∂_x f", "Power[x, D[f, x]]"),
            ("∂_x ∂_y f", "D[D[f, y], x]"),
            ("∂_x f[x]", "D[f[x], x]"),
            ("∂_x f!", "D[Factorial[f], x]"),
            ("∂_x f'", "D[Derivative[1][f], x]"),
            ("∂_x f@g", "D[f[g], x]"),
            ("∂_x f/@g", "D[Map[f, g], x]"),
            ("∂_x f~g~h", "D[g[f, h], x]"),
            ("∂_x f++", "D[Increment[f], x]"),
            ("∂_{x, y} f", "D[f, x, y]"),
            ("∂_{{x, y}} f", "D[f, List[x, y]]"),
            ("∂_{{x, 2}} f", "D[f, List[x, 2]]"),
        ],
    ),
];

/// Where RT-Math reads differently from Mathematica, on purpose: the text,
/// RT-Math's reading, and Mathematica's.
const DEVIATIONS: &[(&str, &str, &str)] = &[
    // `∂_x f` is RT-Math's plain text for the 2D `∂` with a subscript.
    ("∂_x f", "D[f, x]", "(a syntax error)"),
    // Mathematica's 2D form loses `g` here (`D[f, x]`), against its own
    // precedence; RT-Math follows the precedence, as for `∂_x f/g`.
    ("∂_x f g", "Times[D[f, x], g]", "D[f, x]"),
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
    // RFC 0002, "Named characters": `→` and `⧴` are rules.
    ("a→b", "Rule[a, b]", "RightArrow[a, b]"),
    ("a⧴b", "RuleDelayed[a, b]", "a⧴b (one symbol)"),
];

/// Forms the table does not hold: blanks, slots, `%`, and the `:` of
/// `sym:p` and `p:d`, which belongs to the symbol or blank before it. As
/// Mathematica reads them.
const FORMS: Examples = &[
    ("_", "Blank[]"),
    ("x_", "Pattern[x, Blank[]]"),
    ("x__", "Pattern[x, BlankSequence[]]"),
    ("x___", "Pattern[x, BlankNullSequence[]]"),
    ("x_h", "Pattern[x, Blank[h]]"),
    ("_h", "Blank[h]"),
    ("x_.", "Optional[Pattern[x, Blank[]]]"),
    ("_.", "Optional[Blank[]]"),
    ("x_.y", "Times[Optional[Pattern[x, Blank[]]], y]"),
    ("-x_", "Times[-1, Pattern[x, Blank[]]]"),
    ("x_ y_", "Times[Pattern[x, Blank[]], Pattern[y, Blank[]]]"),
    ("x_h_", "Times[Pattern[x, Blank[h]], Blank[]]"),
    // `p:d`
    ("x_:d", "Optional[Pattern[x, Blank[]], d]"),
    ("x_h:d", "Optional[Pattern[x, Blank[h]], d]"),
    ("_:d", "Optional[Blank[], d]"),
    ("x_ :a", "Optional[Pattern[x, Blank[]], a]"),
    ("x _:a", "Times[x, Optional[Blank[], a]]"),
    ("x_:1", "Optional[Pattern[x, Blank[]], 1]"),
    ("x_:-1", "Optional[Pattern[x, Blank[]], -1]"),
    ("_:-1", "Optional[Blank[], -1]"),
    (
        "x_:a|b",
        "Optional[Pattern[x, Blank[]], Alternatives[a, b]]",
    ),
    ("x_:a+b", "Optional[Pattern[x, Blank[]], Plus[a, b]]"),
    (
        "x_h:d|e",
        "Optional[Pattern[x, Blank[h]], Alternatives[d, e]]",
    ),
    ("a_:b?c", "Optional[Pattern[a, Blank[]], PatternTest[b, c]]"),
    ("a+x_:b", "Plus[a, Optional[Pattern[x, Blank[]], b]]"),
    (
        "a+x_:b+c",
        "Plus[a, Optional[Pattern[x, Blank[]], Plus[b, c]]]",
    ),
    // `sym:p`
    ("x:_", "Pattern[x, Blank[]]"),
    ("x:_h", "Pattern[x, Blank[h]]"),
    ("x :a", "Pattern[x, a]"),
    ("x: a", "Pattern[x, a]"),
    ("x:\na", "Pattern[x, a]"),
    ("x:-1", "Pattern[x, -1]"),
    ("x:(a|b)", "Pattern[x, Alternatives[a, b]]"),
    ("x:a+b", "Pattern[x, Plus[a, b]]"),
    ("x:a y_", "Pattern[x, Times[a, Pattern[y, Blank[]]]]"),
    ("x:a?b", "Pattern[x, PatternTest[a, b]]"),
    ("x:(a:b)", "Pattern[x, Pattern[a, b]]"),
    ("a+x:b", "Plus[a, Pattern[x, b]]"),
    ("a+x:b+c", "Plus[a, Pattern[x, Plus[b, c]]]"),
    ("a x:b", "Times[a, Pattern[x, b]]"),
    ("-x:b", "Times[-1, Pattern[x, b]]"),
    ("a.b:c", "Dot[a, Pattern[b, c]]"),
    ("a^x:b", "Power[a, Pattern[x, b]]"),
    ("a^x:b+c", "Power[a, Pattern[x, Plus[b, c]]]"),
    // A `:` inside `p` ends it and gives the default.
    ("x:a:b", "Optional[Pattern[x, a], b]"),
    ("x:a:b:c", "Optional[Pattern[x, a], Pattern[b, c]]"),
    ("{x:a:b}", "List[Optional[Pattern[x, a], b]]"),
    ("x:_:a", "Optional[Pattern[x, Blank[]], a]"),
    ("x:a+y:b", "Optional[Pattern[x, Plus[a, y]], b]"),
    ("x:a b:c", "Optional[Pattern[x, Times[a, b]], c]"),
    ("x:a|y:b", "Optional[Pattern[x, Alternatives[a, y]], b]"),
    ("x:a^y:b", "Optional[Pattern[x, Power[a, y]], b]"),
    ("x:a?y:b", "Optional[Pattern[x, PatternTest[a, y]], b]"),
    ("a+x:b:c", "Plus[a, Optional[Pattern[x, b], c]]"),
    (
        "x:a:b+y:c",
        "Optional[Pattern[x, a], Plus[b, Pattern[y, c]]]",
    ),
    // Inside a default, `sym:p` is a pattern again.
    ("x_:a:b", "Optional[Pattern[x, Blank[]], Pattern[a, b]]"),
    ("_:a:b", "Optional[Blank[], Pattern[a, b]]"),
    (
        "x_:a:b:c",
        "Optional[Pattern[x, Blank[]], Optional[Pattern[a, b], c]]",
    ),
    (
        "x_:a+y:b",
        "Optional[Pattern[x, Blank[]], Plus[a, Pattern[y, b]]]",
    ),
    // Parts.
    ("a[[1]]", "Part[a, 1]"),
    ("a[[1,2]]", "Part[a, 1, 2]"),
    ("a[[1]][[2]]", "Part[Part[a, 1], 2]"),
    ("a[[]]", "Part[a]"),
    ("a[[b[[1]]]]", "Part[a, Part[b, 1]]"),
    ("f[x][[1]]", "Part[f[x], 1]"),
    ("a[[1]][x]", "Part[a, 1][x]"),
    ("-a[[1]]", "Times[-1, Part[a, 1]]"),
    ("a[[1]]^2", "Power[Part[a, 1], 2]"),
    ("a[[1] ]", "Part[a, 1]"),
    ("f@x[[1]]", "f[Part[x, 1]]"),
    // Slots and `%`.
    ("#", "Slot[1]"),
    ("##&", "Function[SlotSequence[1]]"),
    ("##2&", "Function[SlotSequence[2]]"),
    ("#a&", "Function[Slot[\"a\"]]"),
    ("#\"a\"&", "Function[Slot[\"a\"]]"),
    ("#a", "Slot[\"a\"]"),
    ("2#", "Times[2, Slot[1]]"),
    ("%", "Out[]"),
    ("%%", "Out[-2]"),
    ("%%%", "Out[-3]"),
    ("%5", "Out[5]"),
    ("%+1", "Plus[Out[], 1]"),
    ("a%", "Times[a, Out[]]"),
];

/// Text Mathematica rejects, and so does RT-Math.
const ERRORS: &[&str] = &[
    "a[[1,]]",
    ";a",
    "a;\n;b",
    "a\n;b",
    "f::a`b",
    "a~f+g~b",
    "a>>b>>c",
    "<<a.m]",
    "<<a,b",
    "<<a(b)",
    "<<a=b",
    "∂",
    "∂x f",
    "∂_ x",
    "∂_{} f",
    "∂__x f",
    "∂_.f",
    "∂x_y f",
    // Mathematica reads `a[ [1] ]` as `Part[a, 1]`; RT-Math needs `[[`.
    "a[ [1] ]",
    "y_∂",
    "∂_x",
    r"\[PartialD]",
    r"\[PartialD]x f",
    r"a \[PartialD] b",
    "a?b?c",
    "f[a]:b",
    "(x):a",
    "(x_):a",
    "f[x_]:d",
    "1:b",
    "\"s\":b",
    "x_.:a",
    "f/:g)",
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
fn forms_read_as_in_mathematica() {
    for &(src, expected) in FORMS {
        assert_eq!(ff(src), expected, "{src:?}");
    }
    for src in ERRORS {
        assert!(parse(src, &Contexts::default()).is_err(), "{src:?}");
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

#[test]
fn lookups_find_the_first_row() {
    // The index gives the row a scan of the table would.
    let key = |row: &OpInfo| (row.op, row.form, row.power, row.head);
    for &op in Op::ALL {
        let scan = |table: &'static [OpInfo]| table.iter().find(|row| row.op == op).map(key);
        assert_eq!(infix(op).map(key), scan(INFIX), "{op:?}");
        assert_eq!(prefix(op).map(key), scan(PREFIX), "{op:?}");
    }
}
