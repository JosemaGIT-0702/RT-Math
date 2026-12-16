// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Constants stay symbolic.
    ("Pi", "Pi"),
    ("E", "E"),
    ("2 Pi", "2*Pi"),
    // N.
    ("N[Pi]", "3.141592653589793"),
    ("N[E]", "2.718281828459045"),
    ("N[1/3]", "0.3333333333333333"),
    ("N[2]", "2."),
    ("N[I/3]", "0. + 0.3333333333333333*I"),
    ("N[2 Pi I]", "0. + 6.283185307179586*I"),
    ("N[1.5`30]", "1.5"),
    ("N[x]", "x"),
    ("N[{1, 1/2}]", "{1., 0.5}"),
    ("N[f[1/2]]", "f[0.5]"),
    ("N[f[x, 2]]", "f[x, 2.]"),
    ("N[(1/2)[x]]", "0.5[x]"),
    ("N[1/2 -> 1/3]", "0.5 -> 0.3333333333333333"),
    ("N[x -> 2]", "x -> 2."),
    ("N[x_ -> 1/2]", "x_ -> 0.5"),
    ("N[x_ /; x > 1]", "x_ /; x > 1."),
    ("N[<|a -> 1/2, 1/3 -> b|>]", "<|a -> 0.5, 1/3 -> b|>"),
    ("N[Pi x]", "3.141592653589793*x"),
    ("N[2 x^2 + 1/3]", "0.3333333333333333 + 2.*x^2"),
    ("N[a + b I]", "a + (0. + 1.*I)*b"),
    ("N[Sin[1]]", "0.8414709848078965"),
    ("N[Exp[x]]", "2.718281828459045^x"),
    ("N[Pi^2]", "9.869604401089358"),
    ("N[E^2]", "7.38905609893065"),
    ("N[Exp[2]]", "7.38905609893065"),
    ("N[E^-1]", "0.36787944117144233"),
    ("N[E^(1/2)]", "1.6487212707001282"),
    ("N[E^(2 I)]", "-0.4161468365471424 + 0.9092974268256817*I"),
    ("N[2^(1/3)]", "1.2599210498948732"),
    ("N[1/3, 30]", "0.3333333333333333333333333333335`30."),
    ("N[f[1/2], 20]", "f[0.5`20.]"),
    ("N[Hold[0^(-1)]]", "Hold[0.^(-1)]"),
    ("N[Sqrt[2]]", "1.4142135623730951"),
    ("N[Infinity]", "Infinity"),
    ("N[Unevaluated[1/2]]", "0.5"),
    ("N[Unevaluated[1 + 1]]", "2."),
    // Exact exponents stay exact.
    ("N[x^2]", "x^2"),
    ("N[x^(1/2)]", "Sqrt[x]"),
    ("N[1/x]", "x^(-1)"),
    ("N[Sqrt[x]]", "Sqrt[x]"),
    ("N[(x + 1)^2]", "(1. + x)^2"),
    ("N[2^x]", "2.^x"),
    ("N[x^Pi]", "x^3.141592653589793"),
    // Held expressions: converted, not evaluated.
    ("N[Hold[1/2]]", "Hold[1.*0.5]"),
    ("N[HoldForm[1/2]]", "HoldForm[1.*0.5]"),
    ("N[Hold[x^2]]", "Hold[x^2]"),
    ("N[Hold[2^3]]", "Hold[8.]"),
    ("N[Hold[Pi]]", "Hold[3.141592653589793]"),
    ("N[Hold[Pi + 1]]", "Hold[3.141592653589793 + 1.]"),
    ("N[Hold[Sin[1]]]", "Hold[Sin[1.]]"),
    ("N[Hold[1/x]]", "Hold[1./x]"),
    ("N[Hold[1 + 1]]", "Hold[1. + 1.]"),
    // Precision.
    ("N[1/3, MachinePrecision]", "0.3333333333333333"),
    ("N[1.5, 30]", "1.5"),
    ("N[1.5`40, 30]", "1.5`30."),
    ("N[2, 30]", "2.`30."),
    ("N[x, 30]", "x"),
    // Numeric terms next to an inexact number become numbers.
    ("2. Pi", "6.283185307179586"),
    ("1. + Pi", "4.141592653589793"),
    ("x + 1. + Pi", "4.141592653589793 + x"),
    ("1. + Pi + 2. + E", "8.859874482048838"),
    ("1. + Sin[1]", "1.8414709848078965"),
    ("Sin[1.] + Pi", "3.98306363839769"),
    ("Log[2.] + Log[3]", "1.791759469228055"),
    ("2. Sqrt[Pi]", "3.5449077018110318"),
    ("1. + Sqrt[2]", "2.414213562373095"),
    ("x^2 + 1. + Sqrt[3]", "2.732050807568877 + x^2"),
    ("1. Pi x", "3.141592653589793*x"),
    ("(1. + Pi) x", "4.141592653589793*x"),
    ("Pi + 1. I", "3.141592653589793 + 1.*I"),
    ("(1. + I) Pi", "3.141592653589793 + 3.141592653589793*I"),
    ("Sin[Pi/6.]", "0.49999999999999994"),
    ("Sin[0.5 Pi]", "1."),
    ("Log[Pi] + 1.", "2.1447298858494"),
    ("Pi^Pi + 1.", "37.4621596072079"),
    ("1. + Pi + Infinity", "Infinity"),
    ("E^1.5", "4.4816890703380645"),
    ("Pi^0.5", "1.7724538509055159"),
    ("2.^Pi", "8.824977827076287"),
    ("2.^E", "6.5808859910179205"),
    ("Pi^2.", "9.869604401089358"),
    ("2.^(1/3)", "1.2599210498948732"),
    // Others stay.
    ("Pi + 1/2", "1/2 + Pi"),
    ("2. f[1]", "2.*f[1]"),
    ("2. (Pi + x)", "2.*(Pi + x)"),
    ("2. E^x", "2.*E^x"),
    ("2. Pi^x", "2.*Pi^x"),
    ("E^(1. x)", "E^(1.*x)"),
    ("1.5 + Sqrt[2] x", "1.5 + Sqrt[2]*x"),
    ("{1., Pi}", "{1., Pi}"),
    ("f[1., Pi]", "f[1., Pi]"),
    ("2. + Hold[Pi]", "2. + Hold[Pi]"),
    // NumericQ.
    ("NumericQ[1]", "True"),
    ("NumericQ[Pi]", "True"),
    ("NumericQ[I]", "True"),
    ("NumericQ[Sin[1]]", "True"),
    ("NumericQ[Pi + 1]", "True"),
    ("NumericQ[E^2]", "True"),
    ("NumericQ[Log[2, 3]]", "True"),
    ("NumericQ[Sqrt[2] + Pi I]", "True"),
    ("NumericQ[Expand[1]]", "True"),
    ("NumericQ[Sin[x]]", "False"),
    ("NumericQ[f[1]]", "False"),
    ("NumericQ[Infinity]", "False"),
    ("NumericQ[{1}]", "False"),
    ("NumericQ[Hold[1]]", "False"),
    ("NumericQ[\"1\"]", "False"),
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

/// Input, RT-Math's result and Mathematica 15's.
#[rustfmt::skip]
const DIFFERENCES: &[(&str, &str, &str)] = &[
    // A held exponent that is not a number (1/2 is Times[1, Power[2, -1]]
    // unevaluated) stays unevaluated; Mathematica computes the power.
    ("N[Hold[2^(1/2)]]", "Hold[2.^(1.*0.5)]", "Hold[1.4142135623730951]"),
    // Held sums print in the user order once their arguments are in
    // canonical order (step 8c-2).
    ("N[Hold[x + 1/2]]", "Hold[1.*0.5 + x]", "Hold[x + 1.*0.5]"),
    // A known printer bug: a product inside a held product prints without
    // parentheses, and reads back as one product.
    ("N[Hold[1/3 x]]", "Hold[1.*0.3333333333333333*x]", "Hold[(1.*0.3333333333333333)*x]"),
    // libm's log(3.) is an ulp off.
    ("N[Log[2, 3]]", "1.584962500721156", "1.5849625007211563"),
    ("2. Log[3]", "2.197224577336219", "2.1972245773362196"),
    ("E^1.", "2.7182818284590455", "2.718281828459045"),
    // Mathematica's sum has a higher precision than its terms'.
    ("1.`30 + Sqrt[2]", "2.41421356237309504880168872421`30.",
        "2.4142135623730950488016887242096980785696718753769480731767`30.382775685337865"),
    // Big reals print the digits their bits hold; Mathematica's InputForm
    // prints more, and gives the parts of a complex number their own
    // precisions.
    ("N[10^400]", "1.`15.9*^400", "1.`15.954589770191005*^400"),
    ("N[1/3 + I/7, 20]", "0.333333333333333333332`20. + 0.142857142857142857143`20.*I",
        "0.33333333333333333333333333333333333333`20.113899041064776 + \
         0.14285714285714285714285714285714285714`19.745922255770186*I"),
];

#[test]
fn differences_from_mathematica() {
    let k = kernel(&[]);
    for &(input, ours, _) in DIFFERENCES {
        assert_eq!(value(&k, input), ours, "{input}");
    }
}

/// Bad precisions, argument counts and values not available yet are
/// failures.
#[test]
fn failures() {
    let k = kernel(&["$MaxResultSize = 100"]);
    let precbd = |p: &str| {
        format!(
            "N::precbd: Requested precision {p} is not a machine-sized real number between \
             $MinPrecision and $MaxPrecision."
        )
    };
    let unavail = |e: &str| format!("General::unavail: {e} is not available in RT-Math yet.");
    for (input, message) in [
        ("N[1/3, x]", precbd("x")),
        ("N[1/3, -1]", precbd("-1")),
        ("N[1/3, 0]", precbd("0")),
        ("N[1/3, 3 + I]", precbd("3 + I")),
        (
            "N[1/3, {2}]",
            "N::arg: Argument {2} is not of the form {precision, accuracy}.".to_owned(),
        ),
        ("N[1/3, {20, 10}]", unavail("N[1/3, {20, 10}]")),
        ("N[Pi, 30]", unavail("N[Pi, 30]")),
        ("N[{E, x}, 20]", unavail("N[{E, x}, 20]")),
        ("N[E^2, 20]", unavail("N[E^2, 20]")),
        ("1.`30 + Pi", unavail("1.`30. + Pi")),
        ("N[Sin[1], 30]", unavail("Sin[1.`30.]")),
        (
            "N[1/3, 1000]",
            "General::maxsize: The result of N[1/3, 1000] would need more than \
             $MaxResultSize = 100 bytes."
                .to_owned(),
        ),
        (
            "N[]",
            "N::argt: N called with 0 arguments; 1 or 2 arguments are expected.".to_owned(),
        ),
        (
            "N[1, 2, 3]",
            "N::argt: N called with 3 arguments; 1 or 2 arguments are expected.".to_owned(),
        ),
        (
            "NumericQ[]",
            "NumericQ::argx: NumericQ called with 0 arguments; 1 argument is expected.".to_owned(),
        ),
    ] {
        assert_eq!(messages(&k, input), [message.as_str()], "{input}");
        assert!(value(&k, input).starts_with("Failure["), "{input}");
    }
    // A failure is left as it is.
    assert!(value(&k, "N[1/0]").starts_with("Failure[\"infy\""));
}

#[test]
fn attributes_as_in_mathematica() {
    let k = kernel(&[]);
    assert_eq!(
        value(&k, "Attributes[{N, NumericQ, Pi, E, MachinePrecision}]"),
        "{{Protected}, {Protected}, {Constant, Protected, ReadProtected}, \
         {Constant, Protected, ReadProtected}, {Constant, Protected}}"
    );
}

/// A numeric function with no value stays next to an inexact number, as
/// in Mathematica, where `N` gives it inexact arguments.
#[test]
fn numeric_functions_without_values_stay() {
    let k = kernel(&["SetAttributes[nf, NumericFunction]"]);
    assert_eq!(value(&k, "NumericQ[nf[1]]"), "True");
    assert_eq!(value(&k, "2. + nf[1]"), "2. + nf[1]");
    assert_eq!(value(&k, "2. nf[1/2]"), "2.*nf[1/2]");
    assert_eq!(value(&k, "N[2 + nf[1]]"), "2. + nf[1.]");
}

/// Signs and sizes of numeric expressions come from machine values only
/// when those keep about 8 digits and are clear of the boundary, until
/// Phase 3 decides them with ball arithmetic: otherwise the expression
/// stays. Mathematica, with more digits, gives the values in comments.
#[test]
fn untrusted_machine_values_decide_nothing() {
    let k = kernel(&[]);
    for (input, output) in [
        // Infinity: the sum keeps 21 digits fewer than its terms.
        (
            "(10^20 Pi - 314159265358979323846) Infinity",
            "(-314159265358979323846 + 100000000000000000000*Pi)*Infinity",
        ),
        (
            "DirectedInfinity[10^20 Pi - 314159265358979323846]",
            "DirectedInfinity[-314159265358979323846 + 100000000000000000000*Pi]",
        ),
        // I*Pi + Log[-314159265358979323846 + 100000000000000000000*Pi].
        (
            "Log[-(10^20 Pi - 314159265358979323846)]",
            "Log[314159265358979323846 - 100000000000000000000*Pi]",
        ),
        // 0: the sine of a large argument.
        ("Sin[2^30]^Infinity", "Sin[1073741824]^Infinity"),
        // Infinity: the exponent is within 1e-8 of 0.
        ("Infinity^(Pi/10^10)", "Infinity^(Pi/10000000000)"),
        // Mathematica cannot tell either: Infinity::indet.
        (
            "(1 + Pi/10^20)^Infinity",
            "(1 + Pi/100000000000000000000)^Infinity",
        ),
    ] {
        assert_eq!(value(&k, input), output, "{input}");
        assert!(messages(&k, input).is_empty(), "{input}");
    }
}
