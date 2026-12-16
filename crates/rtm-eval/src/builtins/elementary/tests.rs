// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Exp is a power of E.
    ("Exp[x]", "E^x"),
    ("Exp[0]", "1"),
    ("Exp[1]", "E"),
    ("Exp[2]", "E^2"),
    ("Exp[1/2]", "Sqrt[E]"),
    ("Exp[0.]", "1."),
    ("Exp[709.]", "8.218407461554972*^307"),
    ("Exp[-708.]", "3.307553003638408*^-308"),
    // Log.
    ("Log[x]", "Log[x]"),
    ("Log[1.]", "0."),
    ("Log[-1.]", "0. + 3.141592653589793*I"),
    ("Log[-2.]", "0.6931471805599453 + 3.141592653589793*I"),
    ("Log[10.^300]", "690.7755278982137"),
    ("Log[1.*^-300]", "-690.7755278982137"),
    ("Log[1. + I]", "0.3465735902799727 + 0.7853981633974483*I"),
    ("Log[0.6 + 0.8 I]", "0. + 0.9272952180016123*I"),
    ("Log[-1. + 0. I]", "0. + 3.141592653589793*I"),
    ("Log[1.*^300 + 1.*^300 I]", "691.1221014884936 + 0.7853981633974483*I"),
    ("Log[2, x]", "Log[x]/Log[2]"),
    ("Log[x, y]", "Log[y]/Log[x]"),
    ("Log[2., x]", "1.4426950408889634*Log[x]"),
    ("Log[2., 8.]", "3."),
    ("Log[2, 8.]", "3."),
    ("Log[2.`30, 8.]", "3."),
    ("Log[2., 1.]", "0."),
    ("Log[-2., 8.]", "0.1392609706362244 - 0.6311808726237906*I"),
    // Exact values of Log.
    ("Log[1]", "0"),
    ("Log[Infinity]", "Infinity"),
    ("Log[-Infinity]", "Infinity"),
    ("Log[I Infinity]", "Infinity"),
    ("Log[-1]", "I*Pi"),
    ("Log[-2]", "I*Pi + Log[2]"),
    ("Log[-2/3]", "I*Pi - Log[3/2]"),
    ("Log[-1/2]", "I*Pi - Log[2]"),
    ("Log[I]", "(I/2)*Pi"),
    ("Log[-I]", "(-1/2*I)*Pi"),
    ("Log[2 I]", "(I/2)*Pi + Log[2]"),
    ("Log[-3 I]", "(-1/2*I)*Pi + Log[3]"),
    ("Log[I/2]", "(I/2)*Pi - Log[2]"),
    ("Log[1 + I]", "Log[1 + I]"),
    ("Log[1/2]", "-Log[2]"),
    ("Log[1/8]", "-Log[8]"),
    ("Log[2/3]", "-Log[3/2]"),
    ("Log[3/2]", "Log[3/2]"),
    ("Log[8]", "Log[8]"),
    ("Log[E]", "1"),
    ("Log[1/E]", "-1"),
    ("Log[E^2]", "2"),
    ("Log[E^(-3)]", "-3"),
    ("Log[E^(5/2)]", "5/2"),
    ("Log[Sqrt[E]]", "1/2"),
    ("Log[E^Pi]", "Pi"),
    ("Log[E^Sqrt[2]]", "Sqrt[2]"),
    ("Log[E^(I Sqrt[2])]", "I*Sqrt[2]"),
    ("Log[E^(2 I)]", "2*I"),
    ("Log[E^(4 I)]", "4*I - (2*I)*Pi"),
    ("Log[E^(-4 I)]", "-4*I + (2*I)*Pi"),
    ("Log[E^(1 + 4 I)]", "(1 + 4*I) - (2*I)*Pi"),
    ("Log[E^(3 + 7 I)]", "(3 + 7*I) - (2*I)*Pi"),
    ("Log[E^(2 Pi I/3)]", "((2*I)/3)*Pi"),
    ("Log[E^(4 I Pi/3)]", "((-2*I)/3)*Pi"),
    ("Log[E^x]", "Log[E^x]"),
    ("Log[E^(-x)]", "Log[E^(-x)]"),
    ("Log[Sqrt[2]]", "Log[2]/2"),
    ("Log[2^(2/3)]", "(2*Log[2])/3"),
    ("Log[(2/3)^(1/2)]", "-1/2*Log[3/2]"),
    ("Log[1/Sqrt[2]]", "-1/2*Log[2]"),
    ("Log[Sqrt[2]/2]", "-1/2*Log[2]"),
    ("Log[(-2)^(1/3)]", "(I*Pi + Log[2])/3"),
    ("Log[(-1)^(1/3)]", "(I/3)*Pi"),
    ("Log[I^(1/3)]", "(I/6)*Pi"),
    ("Log[(1 + I)^(1/3)]", "Log[(1 + I)^(1/3)]"),
    ("Log[2 Sqrt[2]]", "Log[2*Sqrt[2]]"),
    ("Log[2^x]", "Log[2^x]"),
    ("Log[x^2]", "Log[x^2]"),
    ("Log[-Pi]", "I*Pi + Log[Pi]"),
    ("Log[-2 Pi]", "I*Pi + Log[2*Pi]"),
    ("Log[-2 E]", "I*Pi + Log[2*E]"),
    ("Log[-Sqrt[2]]", "I*Pi + Log[2]/2"),
    ("Log[-E^2]", "2 + I*Pi"),
    ("Log[-1/E]", "-1 + I*Pi"),
    ("Log[I E]", "1 + (I/2)*Pi"),
    ("Log[I Pi]", "Log[I*Pi]"),
    ("Log[2 E]", "Log[2*E]"),
    ("Log[-x]", "Log[-x]"),
    ("Log[-E^(I Pi/3)]", "((-2*I)/3)*Pi"),
    ("Log[-E^(3 I Pi/4)]", "(-1/4*I)*Pi"),
    ("Log[I E^(I Pi/3)]", "((5*I)/6)*Pi"),
    ("Log[2 E^(I Pi/3)]", "Log[2*E^((I/3)*Pi)]"),
    ("Log[E^(I Pi + Sqrt[2])]", "Sqrt[2] + I*Pi"),
    ("Log[E^(-I Pi)]", "I*Pi"),
    ("Log[E^(I Pi)]", "I*Pi"),
    ("Log[2, Infinity]", "Infinity"),
    ("Log[Pi, Infinity]", "Infinity"),
    ("Log[Infinity, Pi]", "0"),
    ("Log[2, 8]", "3"),
    ("Log[4, 2]", "1/2"),
    ("Log[8, 4]", "2/3"),
    ("Log[4, 8]", "3/2"),
    ("Log[9, 3]", "1/2"),
    ("Log[2, 1/8]", "-3"),
    ("Log[1/2, 8]", "-3"),
    ("Log[1/2, 2]", "-1"),
    ("Log[2, Sqrt[2]]", "1/2"),
    ("Log[2, 4^(1/3)]", "2/3"),
    ("Log[2, 2]", "1"),
    ("Log[x, x]", "1"),
    ("Log[E, x]", "Log[x]"),
    ("Log[E, E^3]", "3"),
    ("Log[Sqrt[E], E]", "2"),
    ("Log[Pi, Pi^2]", "2"),
    ("Log[I, -1]", "2"),
    ("Log[x, 1]", "0"),
    ("Log[Infinity, 2]", "0"),
    ("Log[2, 6]", "Log[6]/Log[2]"),
    ("Log[3, 9/4]", "Log[9/4]/Log[3]"),
    ("Log[2, E]", "Log[2]^(-1)"),
    ("Log[2, -8]", "(I*Pi + Log[8])/Log[2]"),
    ("Log[-2, 4]", "Log[4]/(I*Pi + Log[2])"),
    ("Log[-1, 2]", "((-I)*Log[2])/Pi"),
    ("Log[x, x^2]", "Log[x^2]/Log[x]"),
    ("Log[2, 2^x]", "Log[2^x]/Log[2]"),
    ("Log[2^(1/3), 8]", "(3*Log[8])/Log[2]"),
    // Sin, Cos, Tan.
    ("Sin[x]", "Sin[x]"),
    ("Sin[1]", "Sin[1]"),
    ("Cos[0.]", "1."),
    ("Tan[x]", "Tan[x]"),
    ("Sin[3.141592653589793]", "1.2246467991473532*^-16"),
    ("Sin[1.*^22]", "-0.8522008497671888"),
    ("Sin[1.*^300]", "-0.8178819121159085"),
    ("Tan[1.5707963267948966]", "1.633123935319537*^16"),
    ("Sin[1. + I]", "1.2984575814159773 + 0.6349639147847361*I"),
    ("Tan[1. + I]", "0.27175258531951174 + 1.0839233273386946*I"),
    ("Sin[0. + 1. I]", "0. + 1.1752011936438014*I"),
    ("Sin[{1., 2.}]", "{0.8414709848078965, 0.9092974268256817}"),
    // Inexact powers.
    ("2^0.5", "1.4142135623730951"),
    ("1^0.5", "1."),
    ("0^0.5", "0."),
    ("0.^0.5", "0."),
    ("(1/3)^0.5", "0.5773502691896257"),
    ("(-2)^2.", "4."),
    ("(-2.)^3.", "-8."),
    ("(-1)^0.5", "6.123233995736766*^-17 + 1.*I"),
    ("(-4.)^0.5", "1.2246467991473532*^-16 + 2.*I"),
    ("(-8.)^(1/3)", "1.0000000000000002 + 1.7320508075688772*I"),
    ("2^(1.5 I)", "0.5064610459029494 + 0.862262842167567*I"),
    ("2^(2. + 3. I)", "-1.947977671863125 + 3.493620327099486*I"),
    ("(1. + I)^0.5", "1.0986841134678098 + 0.45508986056222733*I"),
    ("I^0.5", "0.7071067811865476 + 0.7071067811865475*I"),
    ("2.`30^0.5", "1.4142135623730951"),
    ("x^1.5", "x^1.5"),
    ("2^0.", "1."),
    ("(2 x)^0.5", "1.4142135623730951*x^0.5"),
];

#[test]
fn values_as_in_mathematica() {
    let k = kernel(&[]);
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(input, expected)| {
            let got = value(&k, input);
            (got != expected).then(|| format!("{input}: {got}, expected {expected}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Input, RT-Math's result and Mathematica 15's (on macOS, whose math
/// library is correctly rounded on these): the `libm` crate is within an
/// ulp but not always correctly rounded (RFC 0001, "Backend"); its `pow`
/// is off in about one case in ten. Phase 3 brings correctly rounded
/// values.
#[rustfmt::skip]
const DIFFERENCES: &[(&str, &str, &str)] = &[
    ("Exp[1.]", "2.7182818284590455", "2.718281828459045"),
    ("Exp[1. + 2. I]", "-1.1312043837568138 + 2.471726672004819*I",
        "-1.1312043837568135 + 2.4717266720048188*I"),
    ("Cos[1. + I]", "0.8337300251311492 - 0.9888977057628651*I",
        "0.8337300251311491 - 0.9888977057628651*I"),
    ("Tan[1. + 20. I]", "7.726035185161153*^-18 + 1.*I", "7.726035185161155*^-18 + 1.*I"),
    ("Sin[1.*^300 + 1. I]", "-1.2620577401517217 - 0.6761944455785777*I",
        "-1.2620577401517215 - 0.6761944455785777*I"),
    ("Log[2. + I, 3.]", "1.0249639296296749 - 0.5905441540968143*I",
        "1.024963929629675 - 0.5905441540968144*I"),
    ("2.^1.5", "2.82842712474619", "2.8284271247461903"),
    ("2.^1.5`30", "2.82842712474619", "2.8284271247461903"),
    ("2^(-0.5)", "0.7071067811865475", "0.7071067811865476"),
    ("2.^1000.5", "1.5153420044823243*^301", "1.5153420044823246*^301"),
    ("(-27.)^(2/3)", "-4.499999999999998 + 7.794228634059948*I",
        "-4.499999999999997 + 7.794228634059947*I"),
    // Mathematica's formula, |x|^y (cos πy + I sin πy), with libm's 2^2.5.
    ("(-2.)^2.5", "1.7319121124709865*^-15 + 5.65685424949238*I",
        "1.7319121124709869*^-15 + 5.656854249492381*I"),
    // RT-Math's are the correctly rounded values here: Mathematica's
    // 10.^300 is the machine number after 1.*^300, and it takes the square
    // root of 10^400 another way.
    ("Sin[10.^300]", "-0.8178819121159085", "-0.40969266440590196"),
    ("(10^400)^0.5", "1.*^200", "1.000000000000022*^200"),
];

#[test]
fn differences_from_mathematica() {
    let k = kernel(&[]);
    for &(input, ours, _) in DIFFERENCES {
        assert_eq!(value(&k, input), ours, "{input}");
    }
}

/// Undefined values are failures (RFC 0002, deviation 4); big reals are
/// not available yet.
#[test]
fn undefined_and_unavailable_values_fail() {
    let k = kernel(&[]);
    let indet = |e: &str| format!("Infinity::indet: Indeterminate expression {e} encountered.");
    let infy = |e: &str| format!("Power::infy: Infinite expression {e} encountered.");
    let general_infy = |e: &str| format!("General::infy: Infinite expression {e} encountered.");
    let unavail = |e: &str| format!("General::unavail: {e} is not available in RT-Math yet.");
    for (input, message) in [
        ("Log[0.]", indet("Log[0.]")),
        ("Log[0. + 0. I]", indet("Log[0. + 0.*I]")),
        ("Log[0., 2.]", indet("Log[0., 2.]")),
        ("Log[2., 0.]", indet("Log[2., 0.]")),
        ("Log[1., 2.]", infy("Log[1., 2.]")),
        ("Log[1, 2]", infy("0^(-1)")),
        ("Log[1, 1]", indet("Log[1, 1]")),
        ("Log[0, 0]", indet("Log[0, 0]")),
        // Infinite values of finite arguments are limits (Mathematica:
        // -Infinity, 0, -Infinity and -Infinity/Log[x]).
        ("Log[0]", general_infy("Log[0]")),
        ("Log[0, 2]", general_infy("Log[0, 2]")),
        ("Log[2, 0]", general_infy("Log[2, 0]")),
        ("Log[x, 0]", general_infy("Log[x, 0]")),
        (
            "Exp[10.^300]",
            "General::ovfl: Overflow occurred in computation.".to_owned(),
        ),
        ("0^(-0.5)", infy("0^(-0.5)")),
        ("0.^(-1.5)", infy("0.^(-1.5)")),
        (
            "0^0.",
            "Power::indet: Indeterminate expression 0^0. encountered.".to_owned(),
        ),
        ("Sin[1.5`30]", unavail("Sin[1.5`30.]")),
        ("Exp[1.5`30]", unavail("Exp[1.5`30.]")),
        ("Log[2.`30]", unavail("Log[2.`30.]")),
        ("Log[2, 8.`30]", unavail("Log[2, 8.`30.]")),
        ("2^1.5`30", unavail("2^1.5`30.")),
        (
            "Log[2., 10^400]",
            unavail(&format!("Log[2., 1{}]", "0".repeat(400))),
        ),
        (
            "Exp[]",
            "Exp::argx: Exp called with 0 arguments; 1 argument is expected.".to_owned(),
        ),
        (
            "Sin[1, 2]",
            "Sin::argx: Sin called with 2 arguments; 1 argument is expected.".to_owned(),
        ),
        (
            "Log[a, b, c]",
            "Log::argt: Log called with 3 arguments; 1 or 2 arguments are expected.".to_owned(),
        ),
    ] {
        assert_eq!(messages(&k, input), [message.as_str()], "{input}");
        assert!(value(&k, input).starts_with("Failure["), "{input}");
    }
}

/// Failures in arguments make the value a failure (`NumericFunction`), and
/// lists thread (`Listable`).
#[test]
fn attributes_as_in_mathematica() {
    let k = kernel(&[]);
    assert_eq!(
        value(&k, "Attributes[{Exp, Log, Sin, Cos, Tan}]"),
        "{{Listable, NumericFunction, Protected, ReadProtected}, \
         {Listable, NumericFunction, Protected}, {Listable, NumericFunction, Protected}, \
         {Listable, NumericFunction, Protected}, {Listable, NumericFunction, Protected}}"
    );
    assert!(value(&k, "Sin[Log[0.]]").starts_with("Failure[\"indet\""));
    assert_eq!(value(&k, "Log[x, 0.]").get(..15), Some("Failure[\"indet\""));
}
