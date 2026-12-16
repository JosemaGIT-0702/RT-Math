// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InputForm` tests: Mathematica's text for each form, the differences,
//! and the round trip expression → text → expression.

use proptest::prelude::*;
use rtm_num::Rational;

use super::*;
use crate::ops;
use crate::parser::parse;
use crate::print::full_form;

/// The expression a `FullForm` text stands for, with `Rational[n, d]` of
/// integers and `Complex[re, im]` of numbers made numbers, and
/// `Association[rule, ...]` made an association outside `Hold`, as
/// Mathematica's evaluator would.
fn expr(src: &str) -> Expr {
    numbers(&parse(src, &Contexts::default()).unwrap_or_else(|e| panic!("{src}: {e}")))
}

fn numbers(e: &Expr) -> Expr {
    numbers_in(e, false)
}

/// [`numbers`], inside a `Hold` if `held`.
fn numbers_in(e: &Expr, held: bool) -> Expr {
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    let held = held
        || [system::Hold, system::HoldForm, system::HoldComplete]
            .iter()
            .any(|&h| head.is_symbol(h));
    if head.is_symbol(system::Rational)
        && let [n, d] = args
        && let (Some(n), Some(d)) = (n.as_number(), d.as_number())
        && let (Some(n), Some(d)) = (n.as_integer(), d.as_integer())
        && let Ok(q) = Rational::new(n.clone(), d.clone())
    {
        return Expr::number(q);
    }
    let args: Vec<Expr> = args.iter().map(|arg| numbers_in(arg, held)).collect();
    if head.is_symbol(system::Complex)
        && let [re, im] = args.as_slice()
        && let (Some(re), Some(im)) = (re.as_number(), im.as_number())
    {
        return Expr::number(Number::complex(re.clone(), im.clone()).unwrap());
    }
    if head.is_symbol(system::Association)
        && !held
        && let Ok(association) = Expr::association(args.iter().cloned())
    {
        return association;
    }
    Expr::normal(numbers_in(head, held), args)
}

fn text(e: &Expr) -> String {
    input_form(e, &Contexts::default()).to_string()
}

fn ff(e: &Expr) -> String {
    full_form(e, &Contexts::default()).to_string()
}

/// Mathematica's `InputForm` of each expression (checked 2026-12-09), as
/// RT-Math writes it too. The expression is given in `FullForm`.
const MATHEMATICA: &[(&str, &str)] = &[
    // Infinities (checked 2026-12-16): `-Infinity` is one piece, never
    // folded into a sum, bracketed like a minus sign.
    ("Power[DirectedInfinity[-1], x]", "(-Infinity)^x"),
    ("f[DirectedInfinity[-1]]", "f[-Infinity]"),
    ("Plus[a, Times[-1, DirectedInfinity[1]]]", "a - Infinity"),
    ("Plus[DirectedInfinity[-1], a]", "-Infinity + a"),
    ("Plus[a, DirectedInfinity[-1]]", "a + -Infinity"),
    ("Times[2, DirectedInfinity[-1]]", "2*-Infinity"),
    ("Times[x, DirectedInfinity[-1]]", "x*-Infinity"),
    ("Times[DirectedInfinity[-1], x]", "-Infinity*x"),
    ("DirectedInfinity[]", "ComplexInfinity"),
    ("Power[DirectedInfinity[1], 2]", "Infinity^2"),
    (
        "List[DirectedInfinity[-1], DirectedInfinity[1.]]",
        "{-Infinity, DirectedInfinity[1.]}",
    ),
    ("Times[DirectedInfinity[1], Power[x, -1]]", "Infinity/x"),
    ("Power[x, DirectedInfinity[-1]]", "x^(-Infinity)"),
    ("Times[-1, DirectedInfinity[-1]]", "-(-Infinity)"),
    ("DirectedInfinity[Complex[0, 1]]", "DirectedInfinity[I]"),
    // Associations (checked 2026-12-14): like lists, never in parentheses.
    // A held `Association[...]` is not evaluated, and stays a call.
    (
        "Association[Rule[a, 1], RuleDelayed[b, 2]]",
        "<|a -> 1, b :> 2|>",
    ),
    ("Association[]", "<||>"),
    (
        "Association[Rule[a, Association[Rule[b, 1]]]]",
        "<|a -> <|b -> 1|>|>",
    ),
    (
        "Association[RuleDelayed[a, CompoundExpression[x, y]]]",
        "<|a :> (x; y)|>",
    ),
    ("Association[Rule[a, Rule[b, c]]]", "<|a -> b -> c|>"),
    ("Association[Rule[Rule[a, b], c]]", "<|(a -> b) -> c|>"),
    (
        "Association[Rule[a, Plus[1, y]], Rule[b, -1], Rule[c, List[1, 2]]]",
        "<|a -> 1 + y, b -> -1, c -> {1, 2}|>",
    ),
    (
        r#"Association[Rule["s", 1.5], Rule[Rational[1, 2], Complex[0, 2]]]"#,
        r#"<|"s" -> 1.5, 1/2 -> 2*I|>"#,
    ),
    (
        "Hold[Association[Rule[a, 1], Rule[b, 2]]]",
        "Hold[Association[a -> 1, b -> 2]]",
    ),
    ("f[Association[Rule[a, 1]]]", "f[<|a -> 1|>]"),
    ("Association[Rule[a, 1]][a]", "<|a -> 1|>[a]"),
    ("Part[Association[Rule[a, 1]], 1]", "<|a -> 1|>[[1]]"),
    ("Power[Association[Rule[a, 1]], 2]", "<|a -> 1|>^2"),
    ("Times[-1, Association[Rule[a, 1]]]", "-<|a -> 1|>"),
    (
        "List[Association[Rule[a, 1]], Association[Rule[a, 1]]]",
        "{<|a -> 1|>, <|a -> 1|>}",
    ),
    // Atoms.
    ("x", "x"),
    ("a`b", "a`b"),
    ("$x", "$x"),
    (r#""a\nb""#, r#""a\nb""#),
    ("1.5", "1.5"),
    ("1.*^-6", "1.*^-6"),
    ("0.00001", "0.00001"),
    ("1.5`30", "1.5`30."),
    ("1.5`30*^40", "1.5`30.*^40"),
    (
        "123456789012345678901234567890",
        "123456789012345678901234567890",
    ),
    ("-5", "-5"),
    ("f[-5]", "f[-5]"),
    ("List[-5, -1.5]", "{-5, -1.5}"),
    ("Rational[1, 3]", "1/3"),
    ("Rational[-2, 3]", "-2/3"),
    ("f[Rational[1, 3]]", "f[1/3]"),
    ("List[Rational[1, 3], Rational[-2, 3]]", "{1/3, -2/3}"),
    ("Null", "Null"),
    ("f[Null]", "f[Null]"),
    ("List[Null, a]", "{Null, a}"),
    ("f[a, Null]", "f[a, Null]"),
    // Calls and lists.
    ("f[a, b]", "f[a, b]"),
    ("f[g][h]", "f[g][h]"),
    ("List[a, b]", "{a, b}"),
    ("List[]", "{}"),
    ("List[Plus[a, b], Rule[c, d]]", "{a + b, c -> d}"),
    ("Plus[a, b][x]", "(a + b)[x]"),
    ("Times[a, b][x]", "(a*b)[x]"),
    ("Power[a, b][x]", "(a^b)[x]"),
    ("Rule[a, b][x]", "(a -> b)[x]"),
    ("Map[f, x][y]", "(f /@ x)[y]"),
    ("(-1)[x]", "(-1)[x]"),
    ("Composition[f, g][x]", "(f @* g)[x]"),
    ("Function[x, x][y]", "Function[x, x][y]"),
    // Sums.
    ("Plus[a, Times[-1, b]]", "a - b"),
    ("Plus[a, -2]", "a - 2"),
    ("Plus[a, -1.5]", "a - 1.5"),
    ("Plus[a, -1.5`30]", "a - 1.5`30."),
    ("Plus[-2, a]", "-2 + a"),
    ("Plus[a, Times[-2, b]]", "a - 2*b"),
    ("Plus[a, Times[-1, b, c]]", "a - b*c"),
    ("Plus[a, Times[-1.5, b]]", "a - 1.5*b"),
    ("Plus[a, Times[b, -2]]", "a + b*-2"),
    ("Plus[a, Times[-1, Plus[b, c]]]", "a - (b + c)"),
    ("Plus[a, Times[-1, Power[b, -1]]]", "a - b^(-1)"),
    ("Plus[a, Times[-1, a, Power[b, -1]]]", "a - a/b"),
    ("Plus[a, Times[-2, Power[b, -1]]]", "a - 2/b"),
    ("Plus[a, Times[-1, 2, b]]", "a - 2*b"),
    ("Plus[a, Times[-1, 2.5, b]]", "a - 2.5*b"),
    ("Plus[a, Times[-1, Times[2, b]]]", "a - 2*b"),
    ("Plus[a, Times[-1, Power[x, -2]]]", "a - x^(-2)"),
    ("Plus[a, Times[-1., b]]", "a - 1.*b"),
    ("Plus[Times[-1, a], b]", "-a + b"),
    ("Plus[Times[-1, a], Times[-1, b]]", "-a - b"),
    ("Plus[Times[-2, a], b]", "-2*a + b"),
    ("Plus[-2, Times[-1, a]]", "-2 - a"),
    ("Plus[a, Times[-1, Times[-1, b]]]", "a - -b"),
    ("Plus[a, Times[-1, Equal[b, c]]]", "a - (b == c)"),
    ("Plus[a, Times[-1, Rule[b, c]]]", "a - (b -> c)"),
    ("Plus[a, Times[-1, Dot[b, c]]]", "a - b . c"),
    ("Plus[a, Times[-1, Times[b, c]]]", "a - b*c"),
    ("Plus[a, 0]", "a + 0"),
    ("Plus[a, Times[0, b]]", "a + 0*b"),
    ("Plus[a, Times[0., b]]", "a + 0.*b"),
    ("Plus[Rational[1, 3], a]", "1/3 + a"),
    ("Plus[a, Rational[1, 3]]", "a + 1/3"),
    // Mathematica does not subtract a negative rational.
    ("Plus[a, Rational[-2, 3]]", "a + -2/3"),
    ("Plus[a, Times[Rational[-2, 3], b]]", "a - (2*b)/3"),
    ("Plus[a, Times[Rational[-1, 3], b]]", "a - b/3"),
    (
        "Plus[a, Times[Rational[-2, 3], Power[x, -1]]]",
        "a - 2/(3*x)",
    ),
    (
        "Plus[a, Times[Rational[-1, 3], Power[x, -1]]]",
        "a - 1/(3*x)",
    ),
    ("Plus[Rational[1, 3], Times[-1, a]]", "1/3 - a"),
    ("Plus[a]", "Plus[a]"),
    ("Plus[]", "Plus[]"),
    ("Plus[-5]", "Plus[-5]"),
    ("Plus[Times[-1, a]]", "Plus[-a]"),
    ("Plus[Equal[a, b], c]", "(a == b) + c"),
    ("Plus[Increment[a], b]", "a++ + b"),
    ("Plus[a, PreIncrement[b]]", "a + ++b"),
    ("Plus[Get[\"a\"], b]", "Get[\"a\"] + b"),
    ("Plus[MessageName[f, \"t\"], 1]", "f::t + 1"),
    // Products and quotients.
    ("Times[2, 3]", "2*3"),
    ("Times[-1, a]", "-a"),
    ("Times[-2, a]", "-2*a"),
    ("Times[a, -1]", "a*-1"),
    ("Times[a, -2]", "a*-2"),
    ("Times[a, -1.5]", "a*-1.5"),
    ("Times[-1.5, a]", "-1.5*a"),
    ("Times[-1.5`30, a]", "-1.5`30.*a"),
    ("Times[-1., a]", "-1.*a"),
    ("Times[-1.5, a, b]", "-1.5*a*b"),
    ("Times[2, 3.5, a]", "2*3.5*a"),
    ("Times[1, a]", "1*a"),
    ("Times[a, 1]", "a*1"),
    ("Times[-1, 1]", "-1*1"),
    ("Times[-1, 2.5]", "-1*2.5"),
    ("Times[-1, 0]", "-1*0"),
    ("Times[-1, 0, a]", "-(0*a)"),
    ("Times[-1, PreIncrement[a]]", "-++a"),
    ("Times[-1, Decrement[a]]", "-a--"),
    ("Plus[a, Times[-1, PreDecrement[b]]]", "a - --b"),
    ("Times[-1, PreDecrement[a], b]", "-(--a*b)"),
    ("PreDecrement[Times[-1, a]]", "--(-a)"),
    ("Times[a, PreDecrement[b]]", "a*--b"),
    ("Times[-1, -1]", "-(-1)"),
    ("Times[-1, -2]", "-(-2)"),
    ("Times[-2, -1]", "-2*-1"),
    ("Times[2, -1]", "2*-1"),
    ("Times[-1, 2, a]", "-(2*a)"),
    ("Times[-1, Times[2, a]]", "-(2*a)"),
    ("Times[-1, 2.5, a]", "-(2.5*a)"),
    ("Times[-1, -1, a]", "-(-a)"),
    ("Times[-1, Times[-1, a]]", "-(-a)"),
    ("Times[-1, Plus[a, b]]", "-(a + b)"),
    ("Times[-1, f[x]]", "-f[x]"),
    ("Times[-1, Power[a, 2]]", "-a^2"),
    ("Times[-1, Power[a, b]]", "-a^b"),
    ("Times[-1, Power[-1, a]]", "-(-1)^a"),
    ("Times[-1, Rule[a, b]]", "-(a -> b)"),
    ("Times[-1, Factorial[a]]", "-a!"),
    ("Times[-1, Dot[a, b]]", "-a . b"),
    ("Times[-1, Equal[a, b]]", "-(a == b)"),
    ("Times[-1, Power[x, -1]]", "-x^(-1)"),
    ("Times[-1, Power[x, -2]]", "-x^(-2)"),
    ("Times[-1, Power[x, Rational[1, 2]]]", "-Sqrt[x]"),
    ("Times[-1, Rational[1, 3]]", "-(1/3)"),
    ("Times[-1, Rational[-1, 3]]", "-(-1/3)"),
    ("Times[-1, Power[a, -1], Power[b, -1]]", "-(1/(a*b))"),
    ("Times[-2, Plus[a, b]]", "-2*(a + b)"),
    ("Times[2, Plus[a, b]]", "2*(a + b)"),
    ("Times[Plus[a, b], c]", "(a + b)*c"),
    ("Times[Plus[a, b], Plus[c, d]]", "(a + b)*(c + d)"),
    ("Times[Plus[a, b], -1]", "(a + b)*-1"),
    ("Times[a, Plus[-1, b]]", "a*(-1 + b)"),
    ("Times[Power[a, b], c]", "a^b*c"),
    ("Times[Factorial[a], b]", "a!*b"),
    ("Times[Dot[a, b], c]", "a . b*c"),
    ("Times[a, Dot[b, c]]", "a*b . c"),
    ("Times[f[a], g[b]]", "f[a]*g[b]"),
    ("Times[a, f]", "a*f"),
    ("Times[Decrement[a], b]", "a--*b"),
    ("Times[Get[\"a\"], b]", "Get[\"a\"]*b"),
    ("Times[Span[a, b], Span[1, All]]", "(a ;; b)*(1 ;; All)"),
    ("Times[a, b, Power[c, -1]]", "(a*b)/c"),
    ("Times[a, Power[x, -2]]", "a/x^2"),
    ("Times[Power[x, -1], a]", "a/x"),
    ("Times[a, Power[x, -1], b]", "(a*b)/x"),
    ("Times[Power[x, -1], -1]", "-1/x"),
    ("Times[Power[x, -1], -2]", "-2/x"),
    ("Times[2, Power[x, -1]]", "2/x"),
    ("Times[Power[x, -1], 2]", "2/x"),
    ("Times[-2, Power[x, -1]]", "-2/x"),
    ("Times[1.5, Power[x, -1]]", "1.5/x"),
    ("Times[-1.5, Power[x, -1]]", "-1.5/x"),
    ("Times[Power[2, -1], a]", "a/2"),
    ("Times[2, Power[3, -1]]", "2/3"),
    ("Times[a, 2, Power[x, -1], 3]", "(a*2*3)/x"),
    ("Times[-2, a, Power[x, -1]]", "(-2*a)/x"),
    ("Times[Power[a, -1], Power[b, -1]]", "1/(a*b)"),
    ("Times[Power[x, -1], Power[y, -1], a, b]", "(a*b)/(x*y)"),
    ("Times[Power[x, -1], Power[y, 2]]", "y^2/x"),
    ("Times[a, Power[b, -1], Power[c, 2]]", "(a*c^2)/b"),
    ("Times[a, b, Power[Plus[c, d], -1]]", "(a*b)/(c + d)"),
    (
        "Times[Plus[a, b], Power[Plus[c, d], -1]]",
        "(a + b)/(c + d)",
    ),
    ("Times[Power[x, -1], Plus[a, b]]", "(a + b)/x"),
    ("Times[Plus[a, Times[-1, b]], Power[c, -1]]", "(a - b)/c"),
    ("Times[2, Plus[a, b], Power[c, -1]]", "(2*(a + b))/c"),
    ("Times[a, Power[Plus[c, d], -2]]", "a/(c + d)^2"),
    ("Times[a, Power[Times[c, d], -1]]", "a/(c*d)"),
    ("Times[b, Power[Times[-1, a], -1]]", "b/(-a)"),
    ("Times[a, Power[x, Times[-1, n]]]", "a/x^n"),
    ("Times[a, Power[x, Times[-1, b]]]", "a/x^b"),
    ("Times[a, Power[x, Times[-2, b]]]", "a/x^(2*b)"),
    ("Times[a, Power[x, -1.5]]", "a/x^1.5"),
    ("Times[a, Power[b, -1.]]", "a/b^1."),
    ("Times[a, Power[x, Rational[-1, 2]]]", "a/Sqrt[x]"),
    ("Times[a, Power[x, Rational[-1, 3]]]", "a/x^(1/3)"),
    ("Times[2, Power[x, Rational[1, 2]]]", "2*Sqrt[x]"),
    ("Times[2, Power[x, Rational[1, 3]]]", "2*x^(1/3)"),
    ("Times[Rational[1, 3], a]", "a/3"),
    ("Times[Rational[2, 3], a]", "(2*a)/3"),
    ("Times[Rational[-2, 3], a]", "(-2*a)/3"),
    ("Times[Rational[-3, 2], a]", "(-3*a)/2"),
    ("Times[a, Rational[2, 3]]", "(a*2)/3"),
    ("Times[a, Rational[-1, 3]]", "(a*-1)/3"),
    ("Times[Rational[-2, 3], a, b]", "(-2*a*b)/3"),
    ("Times[Rational[1, 3], a, b]", "(a*b)/3"),
    ("Times[Rational[1, 3], Plus[a, b]]", "(a + b)/3"),
    ("Times[Rational[-2, 3], Plus[a, b]]", "(-2*(a + b))/3"),
    ("Times[Rational[2, 3], Power[x, -1]]", "2/(3*x)"),
    ("Times[Rational[1, 3], Power[x, -1]]", "1/(3*x)"),
    ("Times[Rational[-2, 3], Power[x, -1]]", "-2/(3*x)"),
    ("Times[Rational[-2, 3], a, Power[x, -1]]", "(-2*a)/(3*x)"),
    ("Times[Power[x, -1], Rational[-1, 3]]", "-1/(x*3)"),
    ("Times[2, Rational[1, 3]]", "2/3"),
    // A leading -1/q is written apart.
    ("Times[Rational[-1, 3], a]", "-1/3*a"),
    ("Times[Rational[-1, 2], a]", "-1/2*a"),
    ("Times[Rational[-1, 3], a, b]", "-1/3*(a*b)"),
    ("Times[Rational[-1, 3], Plus[a, b]]", "-1/3*(a + b)"),
    ("Times[Rational[-1, 3], Power[x, -1]]", "-1/3*1/x"),
    ("Times[Rational[-1, 3], a, Power[x, -1]]", "-1/3*a/x"),
    ("Times[Rational[-1, 3], Power[a, 2]]", "-1/3*a^2"),
    ("Times[Rational[-1, 3], f[x]]", "-1/3*f[x]"),
    ("Times[-1]", "Times[-1]"),
    ("Times[]", "Times[]"),
    ("Times[a]", "Times[a]"),
    ("Times[Power[x, -2]]", "Times[x^(-2)]"),
    // Powers.
    ("Power[x, -1]", "x^(-1)"),
    ("Power[x, -2]", "x^(-2)"),
    ("Power[2, -1]", "2^(-1)"),
    ("Power[x, -1.5]", "x^(-1.5)"),
    ("Power[x, Rational[1, 2]]", "Sqrt[x]"),
    ("Power[x, Rational[-1, 2]]", "1/Sqrt[x]"),
    ("Power[x, Rational[1, 3]]", "x^(1/3)"),
    ("Power[x, Rational[-1, 3]]", "x^(-1/3)"),
    ("Power[a, Rational[-1, 3]]", "a^(-1/3)"),
    ("Power[Rational[1, 3], x]", "(1/3)^x"),
    ("Power[Rational[-2, 3], x]", "(-2/3)^x"),
    ("Power[Power[x, Rational[1, 2]], 2]", "Sqrt[x]^2"),
    ("Power[Plus[a, b], 2]", "(a + b)^2"),
    ("Power[a, Power[b, c]]", "a^b^c"),
    ("Power[Power[a, b], c]", "(a^b)^c"),
    ("Power[2, Power[3, -1]]", "2^3^(-1)"),
    ("Power[-1, x]", "(-1)^x"),
    ("Power[-2, x]", "(-2)^x"),
    ("Power[Times[-1, a], b]", "(-a)^b"),
    ("Power[Times[-1, a], -1]", "(-a)^(-1)"),
    ("Power[1.5, x]", "1.5^x"),
    ("Power[-1.5, x]", "(-1.5)^x"),
    ("Power[a, Times[-1, b]]", "a^(-b)"),
    ("Power[a, Plus[b, c]]", "a^(b + c)"),
    ("Power[a, Times[b, c]]", "a^(b*c)"),
    ("Power[Times[a, b], -1]", "(a*b)^(-1)"),
    ("Power[f[x], 2]", "f[x]^2"),
    ("Power[Part[a, 1], 2]", "a[[1]]^2"),
    ("Power[Factorial[a], 2]", "a!^2"),
    ("Power[a, b, c]", "Power[a, b, c]"),
    ("Power[a]", "Power[a]"),
    // Comparison and logic.
    ("Equal[a, b]", "a == b"),
    ("Equal[a, b, c]", "a == b == c"),
    ("Unequal[a, b]", "a != b"),
    ("Less[a, b, c]", "a < b < c"),
    ("Equal[a, -1]", "a == -1"),
    ("Equal[a, Times[-1, b]]", "a == -b"),
    ("Equal[Plus[a, b], c]", "a + b == c"),
    ("Equal[Equal[a, b], c]", "(a == b) == c"),
    ("Equal[a, Equal[b, c]]", "a == (b == c)"),
    ("Less[Less[a, b], c]", "(a < b) < c"),
    ("Equal[a, Less[b, c]]", "a == (b < c)"),
    ("Equal[Less[a, b], c]", "(a < b) == c"),
    (
        "Inequality[a, Less, b, LessEqual, c]",
        "Inequality[a, Less, b, LessEqual, c]",
    ),
    ("Equal[a]", "Equal[a]"),
    ("Equal[]", "Equal[]"),
    ("SameQ[a, b]", "a === b"),
    ("UnsameQ[a, b, c]", "a =!= b =!= c"),
    ("SameQ[a, Equal[b, c]]", "a === b == c"),
    ("Equal[a, SameQ[b, c]]", "a == (b === c)"),
    ("SameQ[Equal[a, b], c]", "a == b === c"),
    ("SameQ[SameQ[a, b], c]", "(a === b) === c"),
    ("UnsameQ[a, SameQ[b, c]]", "a =!= (b === c)"),
    ("And[a, b]", "a && b"),
    ("Or[a, And[b, c]]", "a || (b && c)"),
    ("And[a, Or[b, c]]", "a && (b || c)"),
    ("Or[And[a, b], c]", "(a && b) || c"),
    ("And[Or[a, b], c]", "(a || b) && c"),
    ("Not[a, b]", "Not[a, b]"),
    ("Element[a, b]", "Element[a, b]"),
    ("Element[a, b, c]", "Element[a, b, c]"),
    ("Element[a, Equal[b, c]]", "Element[a, b == c]"),
    // Other arithmetic operators.
    ("Dot[a, b]", "a . b"),
    ("Dot[a, Times[-1, b]]", "a . (-b)"),
    ("Dot[a, -1]", "a . (-1)"),
    ("Dot[a, Plus[b, c]]", "a . (b + c)"),
    ("Dot[Blank[], b]", "_ . b"),
    ("NonCommutativeMultiply[a, b]", "a**b"),
    ("StringJoin[a, b]", "StringJoin[a, b]"),
    ("StringJoin[\"a\", \"b\"]", "StringJoin[\"a\", \"b\"]"),
    ("Factorial[a]", "a!"),
    ("Factorial2[a]", "a!!"),
    ("Factorial[Factorial[a]]", "(a!)!"),
    ("Factorial[Times[-1, a]]", "(-a)!"),
    ("Factorial[-1]", "(-1)!"),
    ("Factorial[Plus[a, b]]", "(a + b)!"),
    ("Factorial[f[x]]", "f[x]!"),
    ("Factorial[Power[x, 2]]", "(x^2)!"),
    ("Derivative[1][f]", "Derivative[1][f]"),
    ("Derivative[2][f][x]", "Derivative[2][f][x]"),
    ("Derivative[1, 0][f]", "Derivative[1, 0][f]"),
    (
        "Derivative[1][Derivative[1][f]]",
        "Derivative[1][Derivative[1][f]]",
    ),
    ("Derivative[1]", "Derivative[1]"),
    ("D[f, x]", "D[f, x]"),
    ("Increment[a]", "a++"),
    ("PreIncrement[a]", "++a"),
    ("Decrement[a]", "a--"),
    ("PreDecrement[a]", "--a"),
    ("Increment[Increment[a]]", "(a++)++"),
    ("PreIncrement[Increment[a]]", "++(a++)"),
    ("Increment[PreIncrement[a]]", "(++a)++"),
    ("Increment[Times[-1, a]]", "(-a)++"),
    ("Increment[Plus[a, b]]", "(a + b)++"),
    // Parts and spans.
    ("Part[a, 1]", "a[[1]]"),
    ("Part[a, 1, 2]", "a[[1,2]]"),
    ("Part[a]", "a[[]]"),
    ("Part[Plus[a, b], 1]", "(a + b)[[1]]"),
    ("Part[f[x], 1]", "f[x][[1]]"),
    ("Part[Part[a, 1], 2]", "a[[1]][[2]]"),
    ("Part[a, Span[1, 2]]", "a[[1 ;; 2]]"),
    ("Part[Times[-1, a], 1]", "(-a)[[1]]"),
    ("Part[a, 1][x]", "a[[1]][x]"),
    ("Part[a, -1]", "a[[-1]]"),
    ("Span[a, b]", "a ;; b"),
    ("Span[a, All]", "a ;; All"),
    ("Span[1, b]", "1 ;; b"),
    ("Span[1, All]", "1 ;; All"),
    ("Span[a, b, c]", "a ;; b ;; c"),
    ("Span[a, All, c]", "a ;; All ;; c"),
    ("Span[1, All, c]", "1 ;; All ;; c"),
    ("Span[-1, -2]", "-1 ;; -2"),
    ("Span[Times[-1, a], b]", "-a ;; b"),
    ("Span[a]", "Span[a]"),
    // Rules, replacements and assignments.
    ("Rule[a, b]", "a -> b"),
    ("Rule[a, Rule[b, c]]", "a -> b -> c"),
    ("Rule[Rule[a, b], c]", "(a -> b) -> c"),
    ("RuleDelayed[a, b]", "a :> b"),
    ("Rule[a, -1]", "a -> -1"),
    ("Rule[a, b, c]", "Rule[a, b, c]"),
    ("TwoWayRule[a, b]", "a <-> b"),
    ("TwoWayRule[a, Rule[b, c]]", "a <-> (b -> c)"),
    ("Rule[TwoWayRule[a, b], c]", "a <-> b -> c"),
    ("TwoWayRule[TwoWayRule[a, b], c]", "(a <-> b) <-> c"),
    ("ReplaceAll[a, Rule[b, c]]", "a /. b -> c"),
    ("ReplaceAll[ReplaceAll[a, b], c]", "a /. b /. c"),
    ("ReplaceAll[a, ReplaceAll[b, c]]", "a /. (b /. c)"),
    ("ReplaceRepeated[a, b]", "a //. b"),
    ("Set[a, b]", "a = b"),
    ("Set[a, Set[b, c]]", "a = b = c"),
    ("Set[Set[a, b], c]", "(a = b) = c"),
    (
        "SetDelayed[f[Pattern[x, Blank[]]], Power[x, 2]]",
        "f[x_] := x^2",
    ),
    ("UpSet[a, b]", "a ^= b"),
    ("UpSetDelayed[a, b]", "a ^:= b"),
    ("TagSet[f, g[f], b]", "f /: g[f] = b"),
    ("TagSetDelayed[f, g[f], b]", "f /: g[f] := b"),
    ("TagSet[Set[a, b], c, d]", "(a = b) /: c = d"),
    ("TagSet[f, Set[a, b], d]", "f /: (a = b) = d"),
    ("TagSet[f, g, Set[a, b]]", "f /: g = a = b"),
    ("TagSet[TagSet[f, g, h], c, d]", "(f /: g = h) /: c = d"),
    ("TagUnset[f, g[f]]", "TagUnset[f, g[f]]"),
    ("AddTo[a, b]", "a += b"),
    ("SubtractFrom[a, b]", "a -= b"),
    ("TimesBy[a, b]", "a *= b"),
    ("DivideBy[a, b]", "a /= b"),
    ("ApplyTo[a, f]", "a //= f"),
    ("Set[a, Rule[b, c]]", "a = b -> c"),
    ("Rule[a, Set[b, c]]", "a -> (b = c)"),
    ("AddTo[a, Rule[b, c]]", "a += b -> c"),
    ("Rule[a, AddTo[b, c]]", "a -> (b += c)"),
    ("ReplaceAll[a, AddTo[b, c]]", "a /. (b += c)"),
    ("Set[a, Condition[b, c]]", "a = b /; c"),
    ("SetDelayed[a, CompoundExpression[b, c]]", "a := (b; c)"),
    ("Get[\"a.m\"]", "Get[\"a.m\"]"),
    ("Get[a]", "Get[a]"),
    ("Put[a, \"b.m\"]", "Put[a, \"b.m\"]"),
    ("PutAppend[a, \"b.m\"]", "PutAppend[a, \"b.m\"]"),
    // Functions, slots and `%`.
    ("Function[x, Plus[x, 1]]", "Function[x, x + 1]"),
    (
        "Function[List[x, y], Plus[x, y]]",
        "Function[{x, y}, x + y]",
    ),
    ("Function[x, x, Listable]", "Function[x, x, Listable]"),
    ("Slot[1]", "#1"),
    ("Slot[2]", "#2"),
    ("Slot[0]", "#0"),
    ("Slot[\"a\"]", "#a"),
    ("SlotSequence[1]", "##1"),
    ("SlotSequence[2]", "##2"),
    ("SlotSequence[0]", "##0"),
    ("Slot[a]", "Slot[a]"),
    ("Slot[-1]", "Slot[-1]"),
    ("Slot[1.5]", "Slot[1.5]"),
    ("Slot[1, 2]", "Slot[1, 2]"),
    ("Out[]", "%"),
    ("Out[-1]", "%"),
    ("Out[-2]", "%%"),
    ("Out[-3]", "%%%"),
    ("Out[3]", "Out[3]"),
    ("Out[0]", "Out[0]"),
    ("Out[a]", "Out[a]"),
    ("Out[1, 2]", "Out[1, 2]"),
    // Compound expressions and message names.
    ("CompoundExpression[a, b]", "a; b"),
    ("CompoundExpression[Set[a, b], c]", "a = b; c"),
    ("CompoundExpression[Null, a]", "Null; a"),
    ("CompoundExpression[a, Null, b]", "a; Null; b"),
    (
        "CompoundExpression[a, CompoundExpression[b, c]]",
        "a; (b; c)",
    ),
    (
        "CompoundExpression[CompoundExpression[a, b], c]",
        "(a; b); c",
    ),
    ("CompoundExpression[a]", "CompoundExpression[a]"),
    ("CompoundExpression[]", "CompoundExpression[]"),
    ("f[CompoundExpression[a, b]]", "f[a; b]"),
    ("Set[a, CompoundExpression[b, c]]", "a = (b; c)"),
    ("Plus[CompoundExpression[a, b], c]", "(a; b) + c"),
    ("MessageName[f, \"usage\"]", "f::usage"),
    ("MessageName[f, \"tag\", \"en\"]", "f::tag::en"),
    ("MessageName[f, \"a1\"]", "f::a1"),
    ("MessageName[f, \"$a\"]", "f::$a"),
    ("MessageName[f, \"a b\"]", "f::\"a b\""),
    ("MessageName[f, \"1a\"]", "f::\"1a\""),
    ("MessageName[f, \"a`b\"]", "f::\"a`b\""),
    ("MessageName[f, \"\"]", "f::\"\""),
    ("MessageName[f, \"t\"][x]", "f::t[x]"),
    ("MessageName[f, x]", "MessageName[f, x]"),
    ("MessageName[f]", "MessageName[f]"),
    ("MessageName[f[x], \"t\"]", "MessageName[f[x], \"t\"]"),
    (
        "MessageName[Plus[a, b], \"t\"]",
        "MessageName[a + b, \"t\"]",
    ),
    ("MessageName[\"s\", \"t\"]", "MessageName[\"s\", \"t\"]"),
    (
        "MessageName[f, \"t\", \"u\", \"v\"]",
        "MessageName[f, \"t\", \"u\", \"v\"]",
    ),
    // `@` forms.
    ("Map[f, x]", "f /@ x"),
    ("Map[f, Map[g, x]]", "f /@ g /@ x"),
    ("Map[Map[f, g], x]", "(f /@ g) /@ x"),
    ("Map[f, x, List[2]]", "Map[f, x, {2}]"),
    ("Map[f, -1]", "f /@ (-1)"),
    ("Map[f, Times[-1, a]]", "f /@ (-a)"),
    ("Map[Times[-1, a], f]", "(-a) /@ f"),
    ("MapAll[f, x]", "f //@ x"),
    ("Apply[f, x]", "f @@ x"),
    ("Apply[f, Times[-1, a]]", "f @@ (-a)"),
    ("Apply[f, x, List[1]]", "Apply[f, x, {1}]"),
    ("Apply[f, x, 1]", "Apply[f, x, 1]"),
    ("MapApply[f, x]", "f @@@ x"),
    ("Composition[f, g]", "f @* g"),
    ("Composition[f, g, h]", "f @* g @* h"),
    ("Composition[f]", "Composition[f]"),
    ("Composition[f, Times[-1, a]]", "f @* (-a)"),
    ("Composition[Times[-1, a], f]", "(-a) @* f"),
    ("RightComposition[f, g]", "f /* g"),
    ("f[Times[-1, a]]", "f[-a]"),
    // Patterns.
    ("Pattern[x, Blank[]]", "x_"),
    ("Pattern[x, Blank[h]]", "x_h"),
    ("Pattern[x, BlankSequence[]]", "x__"),
    ("Blank[]", "_"),
    ("Blank[h]", "_h"),
    ("BlankSequence[]", "__"),
    ("BlankNullSequence[h]", "___h"),
    ("Blank[f[y]]", "Blank[f[y]]"),
    ("Blank[a, b]", "Blank[a, b]"),
    ("Pattern[x, Alternatives[a, b]]", "x:a | b"),
    ("Pattern[x, f[y]]", "x:f[y]"),
    ("Pattern[x, Plus[a, b]]", "x:a + b"),
    ("Pattern[x, Times[a, b]]", "x:a*b"),
    ("Pattern[x, Power[a, b]]", "x:a^b"),
    ("Pattern[x, Rule[a, b]]", "x:(a -> b)"),
    ("Pattern[x, PatternTest[Blank[], f]]", "x:_?f"),
    ("Pattern[x, Pattern[y, Blank[]]]", "x:(y_)"),
    ("Pattern[x, Blank[f[y]]]", "x:Blank[f[y]]"),
    ("Pattern[f[x], Blank[]]", "Pattern[f[x], _]"),
    ("Pattern[x, b][y]", "(x:b)[y]"),
    ("Pattern[x, Blank[]][y]", "(x_)[y]"),
    ("Part[Pattern[x, Blank[]], 1]", "(x_)[[1]]"),
    ("Plus[a, Pattern[x, b]]", "a + (x:b)"),
    (
        "Plus[Pattern[x, Blank[]], Pattern[y, Blank[]]]",
        "(x_) + (y_)",
    ),
    ("Times[Pattern[x, Blank[]], 2]", "(x_)*2"),
    ("Times[2, Pattern[x, Blank[h]]]", "2*(x_h)"),
    ("Power[Pattern[x, Blank[]], 2]", "(x_)^2"),
    ("Power[Pattern[x, Plus[a, b]], 2]", "(x:a + b)^2"),
    ("Rule[Pattern[x, Blank[]], x]", "x_ -> x"),
    ("Times[2, Blank[]]", "2*_"),
    ("Times[2, Blank[h]]", "2*_h"),
    ("Power[Blank[], 2]", "_^2"),
    ("Plus[BlankSequence[], 1]", "__ + 1"),
    ("Optional[Pattern[x, Blank[]]]", "x_."),
    ("Optional[Blank[]]", "_."),
    ("Optional[Pattern[x, Blank[h]]]", "Optional[x_h]"),
    ("Optional[Blank[h]]", "Optional[_h]"),
    ("Optional[Pattern[x, BlankSequence[]]]", "Optional[x__]"),
    ("Optional[Pattern[x, Blank[]], 0]", "x_:0"),
    ("Optional[Pattern[x, Blank[h]], 0]", "x_h:0"),
    ("Optional[Blank[], 0]", "_:0"),
    ("Optional[Pattern[x, Plus[a, b]], c]", "x:a + b:c"),
    ("Optional[Pattern[x, a], b]", "x:a:b"),
    ("Optional[Pattern[x, Blank[]], Plus[a, b]]", "x_:a + b"),
    ("Optional[Pattern[x, Blank[]], Rule[a, b]]", "x_:(a -> b)"),
    (
        "Optional[Pattern[x, Blank[]], Optional[Pattern[y, Blank[]], 1]]",
        "x_:(y_:1)",
    ),
    (
        "Optional[Pattern[x, Blank[]], Pattern[y, Blank[]]]",
        "x_:y_",
    ),
    ("Pattern[x, Optional[Pattern[y, Blank[]], 1]]", "x:(y_:1)"),
    ("Pattern[x, Optional[Blank[]]]", "x:(_.)"),
    ("Optional[a, b]", "Optional[a, b]"),
    ("Optional[Pattern[x, Blank[]], b, c]", "Optional[x_, b, c]"),
    ("Times[2, Optional[Pattern[x, Blank[]]]]", "2*(x_.)"),
    ("Times[2, Optional[Blank[]]]", "2*(_.)"),
    ("Times[2, Optional[Pattern[x, Blank[]], 1]]", "2*(x_:1)"),
    ("Optional[Pattern[x, Blank[]]][y]", "(x_.)[y]"),
    ("Rule[Optional[Pattern[x, Blank[]]], 1]", "x_. -> 1"),
    ("PatternTest[Pattern[x, Blank[]], f]", "(x_)?f"),
    ("PatternTest[Blank[], NumberQ]", "_?NumberQ"),
    ("PatternTest[x, f[y]]", "x?(f[y])"),
    ("PatternTest[PatternTest[x, f], g]", "(x?f)?g"),
    ("PatternTest[Pattern[x, Blank[]], f][y]", "(x_)?f[y]"),
    ("Times[2, PatternTest[Blank[], f]]", "2*_?f"),
    ("Times[2, PatternTest[Pattern[x, Blank[]], f]]", "2*(x_)?f"),
    (
        "Condition[Pattern[x, Blank[]], Greater[x, 0]]",
        "x_ /; x > 0",
    ),
    ("Condition[a, Condition[b, c]]", "a /; (b /; c)"),
    ("Condition[Condition[a, b], c]", "a /; b /; c"),
    ("Condition[Rule[a, b], c]", "(a -> b) /; c"),
    ("Rule[Condition[a, b], c]", "a /; b -> c"),
    (
        "RuleDelayed[Condition[f[Pattern[x, Blank[]]], Greater[x, 0]], x]",
        "f[x_] /; x > 0 :> x",
    ),
    ("Repeated[a]", "a.."),
    ("RepeatedNull[a]", "a..."),
    ("Repeated[Repeated[a]]", "(a..).."),
    ("Repeated[Plus[a, b]]", "a + b.."),
    ("Repeated[a, 3]", "Repeated[a, 3]"),
    ("Repeated[Blank[]]", "_ .."),
    ("Repeated[BlankSequence[]]", "__ .."),
    ("Repeated[Blank[h]]", "_h.."),
    ("Repeated[1]", "(1).."),
    ("Repeated[Plus[a, 1]]", "a + 1.."),
    ("Repeated[Plus[a, 1.5]]", "a + 1.5.."),
    ("Repeated[f[1]]", "f[1].."),
    ("RepeatedNull[1]", "(1)..."),
    ("Alternatives[a, b, c]", "a | b | c"),
    ("Alternatives[Alternatives[a, b], c]", "(a | b) | c"),
    ("Alternatives[a]", "Alternatives[a]"),
    ("Alternatives[a, Rule[b, c]]", "a | (b -> c)"),
    ("Rule[Alternatives[a, b], c]", "a | b -> c"),
    ("StringExpression[a, b]", "a~~b"),
    ("StringExpression[\"a\", Blank[]]", "\"a\"~~_"),
    ("StringExpression[a, Alternatives[b, c]]", "a~~b | c"),
    ("Alternatives[a, StringExpression[b, c]]", "a | (b~~c)"),
    // Complex numbers (checked 2026-12-14).
    ("Complex[1, 2]", "1 + 2*I"),
    ("Complex[0, 1]", "I"),
    ("Complex[0, -1]", "-I"),
    ("Complex[0, 2]", "2*I"),
    ("Complex[0, -2]", "-2*I"),
    ("Complex[-1, -2]", "-1 - 2*I"),
    ("Complex[-1, 1]", "-1 + I"),
    ("Complex[0, Rational[1, 2]]", "I/2"),
    ("Complex[0, Rational[-1, 2]]", "-1/2*I"),
    ("Complex[0, Rational[-5, 3]]", "(-5*I)/3"),
    ("Complex[Rational[1, 2], Rational[-3, 2]]", "1/2 - (3*I)/2"),
    ("Complex[1., 2.]", "1. + 2.*I"),
    ("Complex[1., 1.]", "1. + 1.*I"),
    ("Complex[0., -1.]", "0. - 1.*I"),
    ("Complex[1.5*^20, 2.*^-20]", "1.5*^20 + 2.*^-20*I"),
    ("Complex[1, 2.`30]", "1 + 2.`30.*I"),
    ("Complex[0, 2.`30]", "2.`30.*I"),
    ("Complex[1.5`20, -2.`30]", "1.5`20. - 2.`30.*I"),
    // A complex number with a real part is a sum, which a sum puts in
    // parentheses, and a negative one is not written after ` - `.
    ("Plus[Complex[1, 2], x]", "(1 + 2*I) + x"),
    ("Plus[x, Complex[1, 2]]", "x + (1 + 2*I)"),
    ("Plus[Complex[0, 2], x]", "2*I + x"),
    ("Plus[x, Complex[0, 2]]", "x + 2*I"),
    ("Plus[x, Complex[0, -2]]", "x + -2*I"),
    ("Plus[x, Complex[-1, -2]]", "x + (-1 - 2*I)"),
    ("Plus[x, Complex[0, 1]]", "x + I"),
    ("Plus[x, Complex[0, -1]]", "x + -I"),
    ("Plus[x, Complex[0, Rational[1, 2]]]", "x + I/2"),
    ("Plus[x, Complex[0, Rational[-1, 2]]]", "x + -1/2*I"),
    (
        "Plus[x, Complex[Rational[1, 2], Rational[-3, 2]]]",
        "x + (1/2 - (3*I)/2)",
    ),
    ("Plus[x, Complex[1., 2.]]", "x + (1. + 2.*I)"),
    ("Plus[Complex[0., -2.], x]", "(0. - 2.*I) + x"),
    ("Plus[Complex[0, 2.`30], x]", "2.`30.*I + x"),
    // A product with a complex coefficient that looks negative is.
    ("Plus[x, Times[Complex[0, -2], y]]", "x - (2*I)*y"),
    ("Plus[x, Times[Complex[0, -1], y]]", "x - I*y"),
    ("Plus[x, Times[Complex[-1, -2], y]]", "x - (1 + 2*I)*y"),
    ("Plus[x, Times[Complex[1, -2], y]]", "x + (1 - 2*I)*y"),
    ("Plus[x, Times[Complex[-1, 2], y]]", "x - (1 - 2*I)*y"),
    ("Plus[x, Times[Complex[-1., -2.], y]]", "x - (1. + 2.*I)*y"),
    (
        "Plus[x, Times[Complex[0, Rational[-1, 2]], y]]",
        "x - (I/2)*y",
    ),
    ("Plus[x, Times[Complex[0., -2.], y]]", "x - (0. + 2.*I)*y"),
    ("Plus[x, Times[Complex[0, -2.`30], y]]", "x - (2.`30.*I)*y"),
    (
        "Plus[x, Times[Complex[0, Rational[-3, 2]], y]]",
        "x - ((3*I)/2)*y",
    ),
    (
        "Plus[x, Times[Complex[Rational[-1, 2], -1], y]]",
        "x - (1/2 + I)*y",
    ),
    // Every complex number but `I` is put in parentheses as a factor.
    ("Times[Complex[1, 2], x]", "(1 + 2*I)*x"),
    ("Times[Complex[0, 2], x]", "(2*I)*x"),
    ("Times[Complex[0, -2], x]", "(-2*I)*x"),
    ("Times[Complex[-1, -2], x]", "(-1 - 2*I)*x"),
    ("Times[Complex[0, 1], x]", "I*x"),
    ("Times[Complex[0, -1], x]", "(-I)*x"),
    ("Times[Complex[0, Rational[1, 2]], x]", "(I/2)*x"),
    ("Times[Complex[0, Rational[-1, 2]], x]", "(-1/2*I)*x"),
    (
        "Times[Complex[Rational[1, 2], Rational[-3, 2]], x]",
        "(1/2 - (3*I)/2)*x",
    ),
    ("Times[x, Complex[1, 2]]", "x*(1 + 2*I)"),
    ("Times[x, Complex[0, -2]]", "x*(-2*I)"),
    ("Times[Complex[0, -1], x, y]", "(-I)*x*y"),
    ("Times[Complex[1, 2], x, y]", "(1 + 2*I)*x*y"),
    ("Times[Complex[1., 2.], x]", "(1. + 2.*I)*x"),
    ("Times[Complex[0., 2.], x]", "(0. + 2.*I)*x"),
    ("Times[2, Complex[1, 2]]", "2*(1 + 2*I)"),
    ("Times[2, Complex[0, 2]]", "2*(2*I)"),
    ("Times[Complex[1, 2], Complex[0, 2]]", "(1 + 2*I)*(2*I)"),
    ("Times[Complex[0, 1], Complex[0, 1]]", "I*I"),
    ("Times[-1, Complex[0, 2]]", "-(2*I)"),
    ("Times[-1, Complex[0, 1]]", "-I"),
    ("Times[-1, Complex[0, -1]]", "-(-I)"),
    ("Times[-1, Complex[0, -2]]", "-(-2*I)"),
    ("Times[-1, Complex[0, Rational[1, 2]]]", "-(I/2)"),
    ("Times[-1, Complex[1, 2]]", "-(1 + 2*I)"),
    ("Times[-1, Complex[1., 2.]]", "-(1. + 2.*I)"),
    ("Times[-1, Complex[1, 2], x]", "-((1 + 2*I)*x)"),
    ("Times[-1, Complex[0, 1], x]", "-(I*x)"),
    ("Times[-1, Complex[-1, -2], x]", "-((-1 - 2*I)*x)"),
    (
        "Times[-1, Complex[0, Rational[-3, 2]], x]",
        "-(((-3*I)/2)*x)",
    ),
    ("Times[x, Power[Complex[1, 2], -1]]", "x/(1 + 2*I)"),
    ("Times[Complex[1, 2], Power[x, -1]]", "(1 + 2*I)/x"),
    ("Times[x, Power[Complex[0, 2], -1]]", "x/(2*I)"),
    ("Times[Complex[1, 2], Rational[1, 2]]", "(1 + 2*I)/2"),
    ("Times[Complex[0, 2], Rational[1, 2]]", "(2*I)/2"),
    ("Times[1, Power[Complex[1, 2], -1]]", "1/(1 + 2*I)"),
    (
        "Times[a, Power[Times[Complex[0, -2], x], -1]]",
        "a/((-2*I)*x)",
    ),
    ("Power[x, Complex[1, 2]]", "x^(1 + 2*I)"),
    ("Power[Complex[1, 2], x]", "(1 + 2*I)^x"),
    ("Power[Complex[0, 2], x]", "(2*I)^x"),
    ("Power[Complex[0, 1], x]", "I^x"),
    ("Power[x, Complex[0, 1]]", "x^I"),
    ("Power[x, Complex[0, 2]]", "x^(2*I)"),
    ("Power[x, Complex[0, -1]]", "x^(-I)"),
    ("Power[x, Complex[0, -2]]", "x^(-2*I)"),
    ("Power[x, Complex[0, Rational[1, 2]]]", "x^(I/2)"),
    ("Power[Complex[0, Rational[1, 2]], x]", "(I/2)^x"),
    ("Power[Complex[0, -2], x]", "(-2*I)^x"),
    ("Power[x, Complex[1., 2.]]", "x^(1. + 2.*I)"),
    ("Power[Complex[1, 2], 2]", "(1 + 2*I)^2"),
    ("Power[Complex[0, 1], 2]", "I^2"),
    ("Power[x, Times[Complex[0, -2], y]]", "x^((-2*I)*y)"),
    ("Power[x, Times[Complex[-1, -2], y]]", "x^((-1 - 2*I)*y)"),
    ("Complex[1, 2][x]", "(1 + 2*I)[x]"),
    ("Complex[0, 1][x]", "I[x]"),
    ("Complex[0, 2][x]", "(2*I)[x]"),
    (
        "List[Complex[1, 2], Complex[0, 2], Complex[0, -2], Complex[-1, -2], Complex[0, 1], \
         Complex[0, -1], Complex[0, Rational[1, 2]], Complex[0, Rational[-1, 2]], \
         Complex[Rational[1, 2], Rational[-3, 2]]]",
        "{1 + 2*I, 2*I, -2*I, -1 - 2*I, I, -I, I/2, -1/2*I, 1/2 - (3*I)/2}",
    ),
    ("f[Complex[1, 2], Complex[0, -2]]", "f[1 + 2*I, -2*I]"),
    ("Rule[Complex[1, 2], Complex[0, 2]]", "1 + 2*I -> 2*I"),
    ("Equal[x, Complex[1, 2]]", "x == 1 + 2*I"),
    ("Factorial[Complex[1, 2]]", "(1 + 2*I)!"),
    ("Dot[Complex[1, 2], x]", "(1 + 2*I) . x"),
    ("Part[Complex[1, 2], 1]", "(1 + 2*I)[[1]]"),
    ("Repeated[Complex[1, 2]]", "1 + 2*I.."),
    ("Repeated[Complex[0, 1]]", "I.."),
    ("Repeated[Complex[0, Rational[1, 2]]]", "I/2.."),
    ("RepeatedNull[Complex[0, Rational[1, 2]]]", "I/2..."),
    ("Optional[Pattern[x, Blank[]], Complex[1, 2]]", "x_:1 + 2*I"),
    ("Span[Complex[1, 2], Complex[0, 2]]", "1 + 2*I ;; 2*I"),
    ("Less[Complex[1, 2], Complex[0, 2]]", "1 + 2*I < 2*I"),
    ("And[Complex[1, 2], Complex[0, 2]]", "1 + 2*I && 2*I"),
    ("Set[Complex[1, 2], Complex[0, 2]]", "1 + 2*I = 2*I"),
];

/// Where RT-Math's `InputForm` differs from Mathematica's on purpose: the
/// expression, RT-Math's text and Mathematica's.
const DEVIATIONS: &[(&str, &str, &str)] = &[
    // A sum or product in the canonical order, as the evaluator leaves it,
    // prints in the user order (RFC 0007, "Display order"); Mathematica
    // prints an unevaluated one as it is.
    (
        "Plus[DirectedInfinity[-1], Times[-1, a]]",
        "-a + -Infinity",
        "-Infinity - a",
    ),
    (
        "Plus[a, Times[-1, Power[3, -1]]]",
        "-3^(-1) + a",
        "a - 3^(-1)",
    ),
    ("Plus[a, Times[-1, -1]]", "-(-1) + a", "a - -1"),
    ("Plus[a, Times[-1, 2]]", "-1*2 + a", "a - 2"),
    ("Plus[a, Times[-1, 2.5]]", "-1*2.5 + a", "a - 2.5"),
    (
        "Plus[a, Times[-1, Power[-1, b]]]",
        "-(-1)^b + a",
        "a - (-1)^b",
    ),
    ("Plus[a, Times[-1, 0]]", "-1*0 + a", "a - 0"),
    (
        "Plus[x, Times[-1, Complex[1, 2]]]",
        "-(1 + 2*I) + x",
        "x - (1 + 2*I)",
    ),
    ("Plus[x, Times[-1, Complex[0, 1]]]", "-I + x", "x - I"),
    // Deviation 13: nested `Flat` heads print as the flattened expression.
    ("Plus[Plus[a, b], c]", "a + b + c", "(a + b) + c"),
    ("Plus[a, Plus[b, c]]", "a + b + c", "a + (b + c)"),
    ("Times[Times[a, b], c]", "a*b*c", "(a*b)*c"),
    ("Times[a, Times[b, c]]", "a*b*c", "a*(b*c)"),
    ("Times[a, Times[b, Power[c, -1]]]", "(a*b)/c", "a*(b/c)"),
    ("Times[Times[a, Power[b, -1]], c]", "(a*c)/b", "(a/b)*c"),
    ("Times[a, Times[-1, b]]", "a*-1*b", "a*(-b)"),
    ("Times[-2, Times[-1, a]]", "-2*-1*a", "-2*(-a)"),
    ("And[a, And[b, c]]", "a && b && c", "a && (b && c)"),
    ("Or[Or[a, b], c]", "a || b || c", "(a || b) || c"),
    ("Dot[Dot[a, b], c]", "a . b . c", "(a . b) . c"),
    (
        "Composition[Composition[f, g], h]",
        "f @* g @* h",
        "(f @* g) @* h",
    ),
    (
        "StringExpression[StringExpression[a, b], c]",
        "a~~b~~c",
        "(a~~b)~~c",
    ),
    // A leading -1 keeps no parentheses that deviation 12 makes needless.
    ("Times[-1, a, b]", "-a*b", "-(a*b)"),
    ("Times[-1, Times[a, b]]", "-a*b", "-(a*b)"),
    ("Times[Times[-1, a], b]", "-a*b", "(-a)*b"),
    ("Times[-1, a, Power[b, -1]]", "-a/b", "-(a/b)"),
    ("Times[-1, Times[a, Power[b, -1]]]", "-a/b", "-(a/b)"),
    (
        "Times[-1, Plus[a, b], Power[c, -1]]",
        "-(a + b)/c",
        "-((a + b)/c)",
    ),
    ("Times[-1, a, Power[b, c]]", "-a*b^c", "-(a*b^c)"),
    ("Times[-1, a, -1]", "-a*-1", "-(a*-1)"),
    ("Times[Times[-1, a], Times[-1, b]]", "-a*-1*b", "(-a)*(-b)"),
    // No stray spaces.
    ("Not[a]", "!a", " !a"),
    ("Not[Not[a]]", "!(!a)", " !( !a)"),
    ("Not[And[a, b]]", "!(a && b)", " !(a && b)"),
    ("Not[Equal[a, b]]", "!a == b", " !a == b"),
    ("Not[Plus[a, b]]", "!a + b", " !a + b"),
    ("And[Not[a], b]", "!a && b", " !a && b"),
    ("And[a, Not[b]]", "a && !b", "a &&  !b"),
    ("Times[a, Not[b]]", "a*(!b)", "a*( !b)"),
    ("Equal[a, Not[b]]", "a == (!b)", "a == ( !b)"),
    ("Plus[Not[a], b]", "(!a) + b", "( !a) + b"),
    ("Rule[a, Not[b]]", "a -> !b", "a ->  !b"),
    ("Function[Plus[Slot[1], 1]]", "#1 + 1 &", "#1 + 1 & "),
    ("Plus[Function[a], 1]", "(a &) + 1", "(a & ) + 1"),
    ("Function[Function[a]]", "(a &) &", "(a & ) & "),
    ("f[Function[a]]", "f[a &]", "f[a & ]"),
    ("Function[a][x]", "(a &)[x]", "(a & )[x]"),
    ("List[Function[b]]", "{b &}", "{b & }"),
    ("Set[a, Function[b]]", "a = b &", "a = b & "),
    ("Rule[a, Function[b]]", "a -> (b &)", "a -> (b & )"),
    ("Function[Rule[a, b]]", "a -> b &", "a -> b & "),
    ("Function[Set[a, b]]", "(a = b) &", "(a = b) & "),
    (
        "Function[CompoundExpression[a, b]]",
        "(a; b) &",
        "(a; b) & ",
    ),
    (
        "Times[Plus[a, b], Function[c]]",
        "(a + b)*(c &)",
        "(a + b)*(c & )",
    ),
    ("Condition[a, Function[b]]", "a /; (b &)", "a /; (b & )"),
    ("Function[Condition[a, b]]", "a /; b &", "a /; b & "),
    ("Repeated[Function[a]]", "(a &)..", "(a & ).."),
    ("Composition[f, Function[a]]", "f @* (a &)", "f @* (a & )"),
    ("Map[Function[a], x]", "(a &) /@ x", "(a & ) /@ x"),
    (
        "PatternTest[x, Function[Greater[Slot[1], 0]]]",
        "x?(#1 > 0 &)",
        "x?(#1 > 0 & )",
    ),
    ("Unset[a]", "a =.", "a =. "),
    ("Unset[Plus[a, b]]", "a + b =.", "a + b =. "),
    ("Plus[Unset[a], b]", "(a =.) + b", "(a =. ) + b"),
    ("CompoundExpression[a, Null]", "a;", "a; "),
    ("CompoundExpression[a, b, Null]", "a; b;", "a; b; "),
    // Mathematica's text for these does not read back as the same.
    ("SlotSequence[\"a\"]", "SlotSequence[\"a\"]", "##a"),
    ("Slot[\"a b\"]", "Slot[\"a b\"]", "#\"a b\""),
    ("Slot[\"1a\"]", "Slot[\"1a\"]", "#\"1a\""),
    ("CompoundExpression[Null]", "CompoundExpression[Null]", "; "),
    ("Repeated[1.]", "(1.)..", "1..."),
    ("Repeated[Dot[a, 1.]]", "a . 1. ..", "a . 1..."),
    ("Times[-1, PreDecrement[a]]", "-(--a)", "---a"),
    ("RepeatedNull[Plus[a, 1.]]", "a + 1. ...", "a + 1...."),
];

#[test]
fn forms_print_as_in_mathematica() {
    for &(src, expected) in MATHEMATICA {
        assert_eq!(text(&expr(src)), expected, "{src}");
    }
}

#[test]
fn deviations() {
    for &(src, expected, mathematica) in DEVIATIONS {
        assert_ne!(expected, mathematica);
        assert_eq!(text(&expr(src)), expected, "{src}");
    }
}

#[test]
fn texts_read_back() {
    // Every text above reads back as an expression equal to the one it was
    // printed from, after the evaluation rules the text relies on, sums and
    // products sorted.
    let ctx = Contexts::default();
    let pairs = MATHEMATICA
        .iter()
        .copied()
        .chain(DEVIATIONS.iter().map(|&(src, ours, _)| (src, ours)));
    for (src, printed) in pairs {
        let back = parse(printed, &ctx).unwrap_or_else(|e| panic!("{printed}: {e}"));
        assert_eq!(
            ff(&orderless(&norm(&back))),
            ff(&orderless(&norm(&expr(src)))),
            "{printed}"
        );
    }
}

#[test]
fn shadowed_symbols_keep_their_context() {
    // `Global`Sqrt`, `Global`Times` print with their contexts, and the
    // `Sqrt` written for a square root is `System`Sqrt`.
    let ctx = Contexts::default();
    let sqrt = Expr::symbol(SymbolId::intern("Global`Sqrt").unwrap());
    let e = Expr::normal(
        system::Power,
        [Expr::normal(sqrt, [expr("x")]), expr("Rational[1, 2]")],
    );
    assert_eq!(text(&e), "Sqrt[Global`Sqrt[x]]");
    let back = parse(&text(&e), &ctx).unwrap();
    assert!(back.has_head(system::Sqrt));
}

#[test]
fn deep_expressions_print() {
    // Printing uses no recursion: far deeper than the parser accepts.
    let depth = 100_000;
    let mut e = expr("x");
    for _ in 0..depth {
        e = Expr::normal(system::Power, [expr("a"), e]);
    }
    assert_eq!(text(&e).len(), 2 * depth + 1);
    let mut e = expr("x");
    for i in 0..depth {
        let rule = if i % 2 == 0 {
            system::Rule
        } else {
            system::Plus
        };
        e = Expr::normal(rule, [e, expr("a")]);
    }
    // `((x -> a) + a -> a) + a`: each `+` puts the rule below it in
    // parentheses.
    let printed = text(&e);
    assert_eq!(
        printed.len(),
        1 + (depth / 2) * (" -> a".len() + "() + a".len())
    );
    let start = format!("{}x -> a) + a -> a) + a", "(".repeat(depth / 2));
    assert!(printed.starts_with(&start));
    // Nested `Plus` flattens without recursion too.
    let mut e = expr("x");
    for _ in 0..depth {
        e = Expr::normal(system::Plus, [e, expr("a")]);
    }
    assert_eq!(text(&e).len(), 1 + 4 * depth);
}

#[test]
fn precedences_follow_the_parser() {
    // Every operator printed with a precedence binds as tightly when the
    // parser reads it, except `||`, which Mathematica prints as if it bound
    // like `&&`.
    for &(head, style) in STYLES {
        let (Style::Flat(_, prec)
        | Style::Run(_, prec)
        | Style::Left(_, prec)
        | Style::Right(_, prec)
        | Style::Prefix(_, prec)
        | Style::Postfix(_, prec)) = style;
        let rows = if matches!(style, Style::Prefix(..)) {
            ops::PREFIX
        } else {
            ops::INFIX
        };
        let row = rows
            .iter()
            .find(|row| row.head == head)
            .unwrap_or_else(|| panic!("{head:?}"));
        let expected = if head == system::Or {
            AND_OR
        } else {
            row.power
        };
        assert_eq!(prec, expected, "{head:?}");
    }
    let power = |op| ops::infix(op).unwrap().power;
    use crate::lexer::Op;
    assert_eq!(TIMES, power(Op::Star));
    assert_eq!(DIVIDE, power(Op::Slash));
    assert_eq!(PLUS, power(Op::Plus));
    assert_eq!(POWER, power(Op::Caret));
    assert_eq!(SPAN, power(Op::SemiSemi));
    assert_eq!(MESSAGE, power(Op::ColonColon));
    assert_eq!(PATTERN_TEST, power(Op::Question));
    assert_eq!(REPEATED, power(Op::DotDot));
    assert_eq!(COMPOUND, power(Op::Semi));
    assert_eq!(MINUS, ops::SIGN);
    assert_eq!(PATTERN, ops::PATTERN);
    assert_eq!(OPTIONAL, ops::OPTIONAL);
}

// --- Round trips -------------------------------------------------------------

/// `e` after the evaluation rules `InputForm` text relies on to read back
/// as the expression it was printed from: `Flat` heads flattened, `Times`
/// sorted with its integers multiplied, rationals as
/// `Times[n, Power[d, -1]]`, products with `I` or a complex number
/// multiplied out and sums of numbers with a complex one added (`1 + 2*I`
/// reads back as `Plus[1, Times[2, I]]`), powers of powers and of products with integer
/// exponents expanded, `Sqrt[x]` as a power, `Out[-1]` as `Out[]`, and
/// `Infinity`, `-Infinity` and `ComplexInfinity` as `DirectedInfinity`.
fn norm(e: &Expr) -> Expr {
    match e.kind() {
        ExprKind::Symbol(system::I) => Expr::number(Number::i()),
        // `Infinity`, `-Infinity` and `ComplexInfinity`.
        ExprKind::Symbol(system::Infinity) => {
            Expr::normal(system::DirectedInfinity, [Expr::from(1)])
        }
        ExprKind::Symbol(system::ComplexInfinity) => Expr::normal(system::DirectedInfinity, []),

        ExprKind::Number(n) if n.is_complex() && n.is_exact() => {
            // As a Gaussian integer over a denominator, as rationals are.
            let denominator = |x: Number| {
                x.as_rational()
                    .map_or(Number::ONE, |q| Number::from(q.denom().clone()))
            };
            let (a, b) = (denominator(n.re()), denominator(n.im()));
            let d = if a == b {
                a
            } else {
                a.checked_mul(&b).unwrap()
            };
            if d == Number::ONE {
                return e.clone();
            }
            norm_times(vec![
                Expr::number(n.checked_mul(&d).unwrap()),
                Expr::normal(system::Power, [Expr::number(d), Expr::from(-1)]),
            ])
        }
        ExprKind::Number(n) => match n.as_rational() {
            Some(q) => norm_times(vec![
                Expr::number(q.numer().clone()),
                Expr::normal(
                    system::Power,
                    [Expr::number(q.denom().clone()), Expr::from(-1)],
                ),
            ]),
            None => e.clone(),
        },
        // `<|a -> 1|>` reads back as `Association[a -> 1]`, which
        // evaluating makes the association again.
        ExprKind::Association(a) => norm(&a.to_normal()),
        // Flattened before its terms are added, as the text reads back:
        // inexact sums depend on the grouping.
        ExprKind::Normal { head, args } if head.is_symbol(system::Plus) => {
            norm_plus(flatten(system::Plus, args).iter().map(norm).collect())
        }
        ExprKind::Normal { head, args } => {
            let head = norm(head);
            let args: Vec<Expr> = args.iter().map(norm).collect();
            match head.as_symbol() {
                Some(system::Times) => {
                    // `-Infinity*x` reads back as `Times[-1, Infinity, x]`,
                    // which evaluates to `Times[DirectedInfinity[-1], x]`.
                    let infinity = Expr::normal(system::DirectedInfinity, [Expr::from(1)]);
                    let mut args = args;
                    if args.len() >= 2
                        && args[0] == Expr::from(-1)
                        && let Some(i) = args.iter().position(|a| *a == infinity)
                    {
                        args[i] = Expr::normal(system::DirectedInfinity, [Expr::from(-1)]);
                        args.remove(0);
                        if let [single] = args.as_slice() {
                            return single.clone();
                        }
                    }
                    norm_times(args)
                }
                Some(system::Power) if args.len() == 2 => {
                    norm_power(args[0].clone(), args[1].clone())
                }
                Some(system::Sqrt) if args.len() == 1 => {
                    let half = norm(&expr("Rational[1, 2]"));
                    norm_power(args[0].clone(), half)
                }
                Some(system::Out) if args == [Expr::from(-1)] => Expr::normal(head, []),
                Some(h) if FLAT.contains(&h) => Expr::normal(head, flatten(h, &args)),
                _ => Expr::normal(head, args),
            }
        }
        _ => e.clone(),
    }
}

/// `e` with the arguments of its sums and products sorted, as evaluating
/// it would: printed in the user order, they read back in that order.
fn orderless(e: &Expr) -> Expr {
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    let mut args: Vec<Expr> = args.iter().map(orderless).collect();
    if head.is_symbol(system::Plus) || head.is_symbol(system::Times) {
        args.sort();
    }
    Expr::normal(orderless(head), args)
}

const FLAT: &[SymbolId] = &[
    system::Plus,
    system::Dot,
    system::NonCommutativeMultiply,
    system::And,
    system::Or,
    system::StringJoin,
    system::Composition,
    system::RightComposition,
    system::StringExpression,
];

/// A sum with its number terms added, in place of the first, if one is
/// complex: `1 + 2*I` reads back as `Plus[1, Times[2, I]]`.
fn norm_plus(terms: Vec<Expr>) -> Expr {
    if !terms
        .iter()
        .any(|t| number_of(t).is_some_and(|n| n.is_complex()))
    {
        return Expr::normal(system::Plus, terms);
    }
    let mut sum = Number::ZERO;
    let mut place = None;
    let mut rest = Vec::new();
    for t in terms {
        match number_of(&t) {
            Some(n) => {
                sum = sum.checked_add(&n).unwrap();
                place.get_or_insert(rest.len());
            }
            None => rest.push(t),
        }
    }
    let sum = norm(&Expr::number(sum));
    if rest.is_empty() {
        return sum;
    }
    rest.insert(place.unwrap(), sum);
    Expr::normal(system::Plus, rest)
}

/// The number a normalized `e` stands for: a number, `Power[d, -1]`, or
/// `Times[n, Power[d, -1]]` with `n` exact and `d` an integer.
fn number_of(e: &Expr) -> Option<Number> {
    if let Some(n) = e.as_number() {
        return Some(n.clone());
    }
    if let Some(d) = reciprocal(e) {
        return d.recip().ok();
    }
    match e.args() {
        [n, r] | [r, n] if e.has_head(system::Times) => {
            let n = n.as_number().filter(|n| n.is_exact())?;
            n.checked_div(&reciprocal(r)?).ok()
        }
        _ => None,
    }
}

/// `d` for `Power[d, -1]` with `d` an integer.
fn reciprocal(e: &Expr) -> Option<Number> {
    match e.args() {
        [d, minus_one] if e.has_head(system::Power) && *minus_one == Expr::from(-1) => {
            d.as_number().filter(|d| d.as_integer().is_some()).cloned()
        }
        _ => None,
    }
}

fn norm_times(args: Vec<Expr>) -> Expr {
    // Products with `I` or a complex number have their exact factors
    // multiplied, as evaluation would (`-(1 + 2*I)` is the number
    // `-1 - 2*I`), apart from the reciprocals of integers, which are
    // multiplied on their own, as below.
    // Inexact factors are kept apart, as reals are below, each turned by a
    // unit into the first quadrant, the unit multiplied with the exact
    // factors; an inexact factor alone is multiplied by a unit left over
    // (`-2.`30*I`). Multiplying by a unit is exact.
    let factors = flatten(system::Times, &args);
    let complex =
        |f: &Expr| f.is_symbol(system::I) || f.as_number().is_some_and(Number::is_complex);
    if factors.iter().any(complex) {
        let mut z = Number::ONE;
        let mut d = Number::ONE;
        let mut inexact = Vec::new();
        let mut rest = Vec::new();
        for f in factors {
            match f.as_number() {
                None if let Some(k) = reciprocal(&f) => d = d.checked_mul(&k).unwrap(),
                _ if f.is_symbol(system::I) => z = z.checked_mul(&Number::i()).unwrap(),
                Some(n) if n.is_exact() => z = z.checked_mul(n).unwrap(),
                Some(n) => {
                    let (unit, turned) = first_quadrant(n);
                    z = z.checked_mul(&unit).unwrap();
                    inexact.push(turned);
                }
                None => rest.push(f),
            }
        }
        let i = Number::i();
        let units = [Number::ONE, Number::MINUS_ONE, -&i, i];
        if let [x] = inexact.as_mut_slice()
            && units.contains(&z)
        {
            *x = x.checked_mul(&z).unwrap();
            z = Number::ONE;
        }
        rest.extend(inexact.into_iter().map(Expr::number));
        if d != Number::ONE {
            rest.push(Expr::normal(
                system::Power,
                [Expr::number(d), Expr::from(-1)],
            ));
        }
        if !z.is_complex() {
            rest.push(Expr::number(z));
            return norm_real_times(rest);
        }
        rest.push(Expr::number(z));
        rest.sort_by_cached_key(ff);
        return match rest.len() {
            1 => rest.pop().unwrap(),
            _ => Expr::normal(system::Times, rest),
        };
    }
    norm_real_times(args)
}

/// `(u, m)` with `n = u*m`, `u` one of 1, `I`, -1, `-I` and `m` in the
/// first quadrant: its real part positive and its imaginary part not
/// negative, or 0, and real if its imaginary part is 0 (`I*1.5` and `1.5`
/// beside `I` give the same).
fn first_quadrant(n: &Number) -> (Number, Number) {
    let (re, im) = (n.re(), n.im());
    let i = Number::i();
    let unit = if re.is_negative() && !im.is_positive() {
        Number::MINUS_ONE
    } else if !re.is_positive() && im.is_positive() {
        i
    } else if !re.is_negative() && im.is_negative() {
        -&i
    } else {
        Number::ONE
    };
    let turned = n.checked_mul(&unit.conjugate()).unwrap();
    if turned.im().is_zero() {
        return (unit, turned.re());
    }
    (unit, turned)
}

fn norm_real_times(args: Vec<Expr>) -> Expr {
    // The integer factors multiplied, with the signs of the reals, which are
    // kept apart and not multiplied (`(2.5*1e-20)*-3` and `2.5*(1e-20*-3)`
    // differ in the last bit); and the reciprocals of integers multiplied:
    // `2/(3*2)` reads back with `Power[6, -1]`.
    let mut c = Number::ONE;
    let mut d = Number::ONE;
    let mut reals = Vec::new();
    let mut rest = Vec::new();
    for f in flatten(system::Times, &args) {
        let integer = |e: &Expr| e.as_number().filter(|n| n.as_integer().is_some()).cloned();
        if let Some(n) = f.as_number() {
            if n.as_integer().is_some() {
                c = c.checked_mul(n).unwrap();
            } else if n.is_negative() {
                c = -&c;
                reals.push(-n);
            } else {
                reals.push(n.clone());
            }
        } else if let [b, e] = f.args()
            && f.has_head(system::Power)
            && *e == Expr::from(-1)
            && let Some(n) = integer(b)
        {
            d = d.checked_mul(&n).unwrap();
        } else {
            rest.push(f);
        }
    }
    let mut reals: Vec<Expr> = reals.into_iter().map(Expr::number).collect();
    reals.sort_by_cached_key(ff);
    // `- 2.5*b` reads back with `Times[-1, 2.5, b]`, Mathematica's `-2.5*b`.
    if c == Number::MINUS_ONE
        && let Some(x) = reals.first_mut()
    {
        *x = Expr::number(-x.as_number().unwrap());
        c = Number::ONE;
    }
    rest.extend(reals);
    if d != Number::ONE {
        rest.push(Expr::normal(
            system::Power,
            [Expr::number(d), Expr::from(-1)],
        ));
    }
    if c != Number::ONE {
        rest.push(Expr::number(c));
    }
    rest.sort_by_cached_key(ff);
    match rest.len() {
        0 => Expr::from(1),
        1 => rest.pop().unwrap(),
        _ => Expr::normal(system::Times, rest),
    }
}

fn norm_power(base: Expr, exponent: Expr) -> Expr {
    if exponent
        .as_number()
        .is_some_and(|n| n.as_integer().is_some())
    {
        if base.has_head(system::Times) {
            let factors = base
                .args()
                .iter()
                .map(|f| norm_power(f.clone(), exponent.clone()));
            return norm_times(factors.collect());
        }
        if let [b, e] = base.args()
            && base.has_head(system::Power)
        {
            return norm_power(b.clone(), norm_times(vec![e.clone(), exponent]));
        }
    }
    Expr::normal(system::Power, [base, exponent])
}

/// Symbols, including ones the printer treats specially.
const NAMES: &[&str] = &[
    "Global`a",
    "Global`b",
    "Global`x",
    "Global`f",
    "System`Null",
    "System`All",
    "System`Less",
    "TRound`y",
];

fn leaf() -> impl Strategy<Value = Expr> {
    let symbol =
        proptest::sample::select(NAMES).prop_map(|s| Expr::symbol(SymbolId::intern(s).unwrap()));
    let number = proptest::sample::select(
        &[
            "0",
            "1",
            "2",
            "-1",
            "-2",
            "-3",
            "1.5",
            "-1.5",
            "1.",
            "-1.",
            "2.5`20",
            "-2.5`20",
            "1.*^-20",
            "Rational[1, 2]",
            "Rational[-1, 2]",
            "Rational[1, 3]",
            "Rational[-1, 3]",
            "Rational[2, 3]",
            "Rational[-2, 3]",
            "Complex[1, 2]",
            "Complex[0, 1]",
            "Complex[0, -1]",
            "Complex[0, 2]",
            "Complex[0, -2]",
            "Complex[-1, -2]",
            "Complex[-1, 2]",
            "Complex[0, Rational[1, 2]]",
            "Complex[0, Rational[-3, 2]]",
            "Complex[Rational[1, 2], Rational[-3, 2]]",
            "Complex[1., -2.]",
            "Complex[0., 2.]",
            "Complex[0, 2.5`20]",
            "Complex[-1.5`20, 2.5`20]",
        ][..],
    )
    .prop_map(expr);
    let string =
        proptest::sample::select(&["\"t\"", "\"a b\"", "\"1a\"", "\"\""][..]).prop_map(expr);
    prop_oneof![4 => symbol, 3 => number, 1 => string]
}

/// Heads with a form of their own, many times each.
fn head() -> impl Strategy<Value = Expr> {
    let special = [
        system::Plus,
        system::Times,
        system::Power,
        system::List,
        system::Part,
        system::CompoundExpression,
        system::Span,
        system::MessageName,
        system::Pattern,
        system::Optional,
        system::PatternTest,
        system::Blank,
        system::BlankSequence,
        system::BlankNullSequence,
        system::Slot,
        system::SlotSequence,
        system::Out,
        system::TagSet,
        system::TagSetDelayed,
        system::Repeated,
        system::RepeatedNull,
        system::Sqrt,
        system::Rational,
        system::Inequality,
    ];
    let heads: Vec<SymbolId> = special
        .into_iter()
        .chain(STYLES.iter().map(|&(h, _)| h))
        .collect();
    let heads = proptest::sample::select(heads).prop_map(Expr::symbol);
    // Plus and Times more often: they have the most rules.
    let arithmetic = proptest::sample::select(&[system::Plus, system::Times, system::Power][..])
        .prop_map(Expr::symbol);
    prop_oneof![3 => heads, 2 => arithmetic, 1 => leaf()]
}

fn tree() -> impl Strategy<Value = Expr> {
    leaf().prop_recursive(4, 48, 4, |inner| {
        let rule = (inner.clone(), inner.clone(), any::<bool>()).prop_map(|(k, v, delayed)| {
            let head = if delayed {
                system::RuleDelayed
            } else {
                system::Rule
            };
            Expr::normal(head, [k, v])
        });
        prop_oneof![
            5 => (head(), proptest::collection::vec(inner.clone(), 0..4))
                .prop_map(|(h, args)| numbers(&Expr::normal(h, args))),
            1 => (inner.clone(), proptest::collection::vec(inner, 0..3))
                .prop_map(|(h, args)| Expr::normal(h, args)),
            1 => proptest::collection::vec(rule, 0..3)
                .prop_map(|rules| Expr::association(rules).unwrap()),
        ]
    })
}

proptest! {
    #[test]
    fn input_form_reads_back(e in tree()) {
        let ctx = Contexts::default();
        let printed = text(&e);
        let mut parser = crate::Parser::new(&printed);
        let statement = parser
            .next_statement(&ctx)
            .expect("a statement")
            .map_err(|err| TestCaseError::fail(format!("{printed}: {err}\n{}", ff(&e))))?;
        prop_assert!(parser.next_statement(&ctx).is_none(), "{}", printed);
        // Text written by `InputForm` reads without warnings.
        prop_assert!(statement.warnings.is_empty(), "{}", printed);
        let back = statement.expr;
        prop_assert_eq!(
            ff(&orderless(&norm(&back))),
            ff(&orderless(&norm(&e))),
            "{} from {}",
            printed,
            ff(&e)
        );
    }

    /// Every span of a parsed statement covers the text of its node: read
    /// alone, it gives the same expression, and it lies inside the span of
    /// each enclosing node.
    #[test]
    fn spans_cover_their_nodes(e in tree()) {
        let ctx = Contexts::default();
        let printed = text(&e);
        let statement = crate::Parser::new(&printed)
            .with_spans()
            .next_statement(&ctx)
            .expect("a statement")
            .map_err(|err| TestCaseError::fail(format!("{printed}: {err}")))?;
        let spans = &statement.spans;
        // Walk the tree with the span of the nearest enclosing node.
        let mut stack = vec![(statement.expr.clone(), statement.span)];
        let mut in_tree = std::collections::HashSet::new();
        while let Some((node, outer)) = stack.pop() {
            in_tree.insert(node.as_ptr());
            let mut around = outer;
            if let Some(span) = spans.get(&node) {
                prop_assert!(
                    outer.start <= span.start && span.end <= outer.end,
                    "{:?} outside {:?} in {}", span, outer, printed
                );
                let alone = &printed[span.start..span.end];
                let back = parse(alone, &ctx)
                    .map_err(|err| TestCaseError::fail(format!("{alone:?} in {printed}: {err}")))?;
                prop_assert_eq!(ff(&back), ff(&node), "{:?} in {}", alone, printed);
                around = span;
            }
            for part in node.head().into_iter().chain(node.args()) {
                stack.push((part.clone(), around));
            }
        }
        // Every node with a span is in the tree.
        for (node, _) in spans.iter() {
            prop_assert!(in_tree.contains(&node.as_ptr()), "{} in {}", ff(node), printed);
        }
    }
}
