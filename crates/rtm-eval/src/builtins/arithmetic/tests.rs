// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Numbers.
    ("1 + 2", "3"),
    ("Plus[1, 2.5, I]", "3.5 + 1.*I"),
    ("I I", "-1"),
    ("2 x 3", "6*x"),
    ("Plus[]", "0"),
    ("Times[]", "1"),
    ("Plus[x]", "x"),
    ("Times[x]", "x"),
    // Zeros.
    ("x + 0", "x"),
    ("x + 0.", "0. + x"),
    ("0 x", "0"),
    ("0. x", "0."),
    // Like terms.
    ("x + x", "2*x"),
    ("x + 2. x", "3.*x"),
    ("x - x", "0"),
    ("2. x - 2. x", "0."),
    ("x + 0.5 x - 1.5 x", "0."),
    ("y + 2. x - 2. x", "0. + y"),
    ("3 x + y - 3 x", "y"),
    ("a b + 2 b a", "3*a*b"),
    ("x*2.*y + x*y", "3.*x*y"),
    ("I x + 2 I x", "(3*I)*x"),
    ("2 (a + b) + 3 (a + b)", "5*(a + b)"),
    ("-(-x)", "x"),
    ("x y + y x", "2*x*y"),
    ("2 (a + b)", "2*(a + b)"),
    // Like factors.
    ("x x", "x^2"),
    ("x^2 x^3", "x^5"),
    ("x x^a", "x^(1 + a)"),
    ("x^a x^b", "x^(a + b)"),
    ("x/x", "1"),
    ("x^a/x^a", "1"),
    ("x^(1/2) x^(1/2)", "x"),
    ("(a + b) (a + b)", "(a + b)^2"),
    ("(a + b)/(a + b)", "1"),
    ("x^2 x", "x^3"),
    ("1/x x^2", "x"),
    ("x^0.5 x^0.5", "x^1."),
    // Minus, Subtract, Divide.
    ("Minus[x]", "-x"),
    ("Subtract[a, b]", "a - b"),
    ("Divide[a, b]", "a/b"),
    ("Subtract[5, 2]", "3"),
    // Infinities.
    ("Infinity", "Infinity"),
    ("-Infinity", "-Infinity"),
    ("Infinity + 1", "Infinity"),
    ("Infinity + x", "Infinity"),
    ("Infinity + I", "Infinity"),
    ("Infinity + 2.5", "Infinity"),
    ("Infinity + Infinity", "Infinity"),
    ("x - Infinity", "-Infinity"),
    ("2 Infinity", "Infinity"),
    ("-2 Infinity", "-Infinity"),
    ("2. Infinity", "Infinity"),
    ("1.5 Infinity", "Infinity"),
    ("x Infinity", "x*Infinity"),
    ("Infinity Infinity", "Infinity"),
    ("Infinity (-Infinity)", "-Infinity"),
    ("I Infinity", "DirectedInfinity[I]"),
    ("I x Infinity", "x*DirectedInfinity[I]"),
    ("Infinity Infinity x", "x*Infinity"),
    ("Pi Infinity", "Infinity"),
    ("-Pi Infinity", "-Infinity"),
    ("(1 - Pi) Infinity", "-Infinity"),
    ("(Pi - 22/7) Infinity", "-Infinity"),
    ("Sqrt[2] Infinity", "Infinity"),
    ("Log[2] Infinity", "Infinity"),
    ("Sin[1] Infinity", "Infinity"),
    ("Infinity/Pi", "Infinity"),
    ("Infinity/(1 - Pi)", "-Infinity"),
    ("Infinity/Log[2]", "Infinity"),
    ("I Pi Infinity", "DirectedInfinity[I]"),
    ("Pi x Infinity", "x*Infinity"),
    ("Infinity Infinity Pi", "Infinity"),
    ("Pi DirectedInfinity[x]", "DirectedInfinity[x]"),
    ("Infinity + Pi", "Infinity"),
    ("-Infinity + Sqrt[2]", "-Infinity"),
    ("DirectedInfinity[Pi]", "Infinity"),
    ("DirectedInfinity[1 - Pi]", "-Infinity"),
    ("DirectedInfinity[Sin[1]]", "Infinity"),
    ("DirectedInfinity[2]", "Infinity"),
    ("DirectedInfinity[1.]", "Infinity"),
    ("DirectedInfinity[-3/2]", "-Infinity"),
    ("DirectedInfinity[1 + I]", "DirectedInfinity[(1 + I)/Sqrt[2]]"),
    ("DirectedInfinity[-1.5]", "-Infinity"),
    ("DirectedInfinity[2 I]", "DirectedInfinity[I]"),
    ("DirectedInfinity[3 + 4 I]", "DirectedInfinity[3/5 + (4*I)/5]"),
    ("DirectedInfinity[x]", "DirectedInfinity[x]"),
    ("2 DirectedInfinity[x]", "DirectedInfinity[x]"),
    ("2 DirectedInfinity[x] DirectedInfinity[y]", "DirectedInfinity[x*y]"),
    ("Infinity + DirectedInfinity[I] + x + 1", "DirectedInfinity[I] + Infinity"),
    ("Infinity + DirectedInfinity[x]", "Infinity + DirectedInfinity[x]"),
    ("Infinity + (-Infinity) x", "x*-Infinity + Infinity"),
    ("x^2 Infinity", "x^2*Infinity"),
    // Order of terms and factors.
    ("x + y + x", "2*x + y"),
    ("Sqrt[x^2 y]", "Sqrt[x^2*y]"),
    ("c + x^2 + b a + y + x + 1 + y^2", "1 + a*b + c + x + x^2 + y + y^2"),
    ("y x^2 3 z", "3*x^2*y*z"),
    // A sign taken into a sum.
    ("-(p + q)", "-p - q"),
    ("-1/2 (p + q)", "(-p - q)/2"),
    ("-(p - q)", "-p + q"),
    ("-(1/2 + p)", "-1/2 - p"),
    ("-(-p - q)", "p + q"),
    ("-(x + 2 y)", "-x - 2*y"),
    ("-2 (a + b)/2", "-a - b"),
    ("x - (a + b)", "-a - b + x"),
    ("-(p + q) + (r + s)", "-p - q + r + s"),
    ("Times[-1, x, Plus[p, q], Power[x, -1]]", "-p - q"),
    ("Times[-1, Plus[2., p]]", "-2. - p"),
    ("-1/3 (1 + p)", "(-1 - p)/3"),
    ("Times[-1, Plus[I, p]]", "-I - p"),
    ("Times[-1, Plus[p, q]]^2", "(-p - q)^2"),
    ("Times[2, -1/2, Plus[p, q]]", "-p - q"),
    ("Times[-1, Plus[p, q], Plus[p, q]]", "-(p + q)^2"),
    ("-3 (p + q)", "-3*(p + q)"),
    ("-1. (p + q)", "-1.*(p + q)"),
    ("I (p + q)", "I*(p + q)"),
    // Listable.
    ("{1, 2} + 1", "{2, 3}"),
    ("{a, b} {c, d}", "{a*c, b*d}"),
];

/// Input, RT-Math's result and Mathematica 15's.
#[rustfmt::skip]
const DEVIATIONS: &[(&str, &str, &str)] = &[
    // `-a*b` prints without parentheses: RT-Math reads it back as
    // `Times[-1, a, b]` (deviation 12).
    ("-y (p + q)", "-(p + q)*y", "-((p + q)*y)"),
    ("-(p + q)^2 y", "-(p + q)^2*y", "-((p + q)^2*y)"),
    ("Times[-1, Plus[a b, c]]", "-a*b - c", "-(a*b) - c"),
    // Mathematica reads `-(p + q) y` as `Times[Times[-1, p + q], y]`,
    // whose inner product takes the sign into the sum, and RT-Math as
    // `Times[-1, p + q, y]` (deviation 13), which keeps it.
    ("-(p + q) (r + s)", "-(p + q)*(r + s)", "(-p - q)*(r + s)"),
    ("-(p + q) y", "-(p + q)*y", "(-p - q)*y"),
    ("-(a + b)/c", "-(a + b)/c", "(-a - b)/c"),
];

#[test]
fn deviations() {
    let k = kernel(&[]);
    for &(input, ours, _) in DEVIATIONS {
        assert_eq!(value(&k, input), ours, "{input}");
    }
}

#[test]
fn arithmetic_as_in_mathematica() {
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

/// Undefined results are failures (RFC 0002, deviation 4), with
/// Mathematica's messages where it has one.
#[test]
fn undefined_results_fail() {
    let k = kernel(&[]);
    for (input, message) in [
        (
            "Infinity - Infinity + x",
            "Infinity::indet: Indeterminate expression x + -Infinity + Infinity encountered.",
        ),
        (
            "0 x Infinity",
            "Infinity::indet: Indeterminate expression 0*x*Infinity encountered.",
        ),
        (
            "0. Infinity",
            "Infinity::indet: Indeterminate expression 0.*Infinity encountered.",
        ),
        (
            "DirectedInfinity[I] + DirectedInfinity[-I]",
            "Infinity::indet: Indeterminate expression DirectedInfinity[-I] + DirectedInfinity[I] encountered.",
        ),
        (
            "ComplexInfinity",
            "General::undef: ComplexInfinity is not a defined value in RT-Math.",
        ),
        (
            "Indeterminate",
            "General::undef: Indeterminate is not a defined value in RT-Math.",
        ),
        (
            "DirectedInfinity[0]",
            "General::undef: DirectedInfinity[0] is not a defined value in RT-Math.",
        ),
        (
            "DirectedInfinity[]",
            "General::undef: ComplexInfinity is not a defined value in RT-Math.",
        ),
        (
            "Minus[a, b]",
            "Minus::argx: Minus called with 2 arguments; 1 argument is expected.",
        ),
        (
            "Subtract[a]",
            "Subtract::argr: Subtract called with 1 argument; 2 arguments are expected.",
        ),
    ] {
        assert_eq!(messages(&k, input), [message], "{input}");
        assert!(value(&k, input).starts_with("Failure["), "{input}");
    }
    // A failure propagates through arithmetic.
    let got = value(&k, "1 + x (Infinity - Infinity)");
    assert!(got.starts_with("Failure[\"indet\""), "{got}");
}

/// `Plus` and `Times` have `OneIdentity` and defaults, so `a_. x + b_.`
/// matches `x`, `2 x` and `3 + x` (Mathematica 15's results).
#[test]
fn optional_terms_and_factors() {
    let k = kernel(&[]);
    assert_eq!(
        value(
            &k,
            "Cases[{x, 2 x, 2 x + 3, 3 + x, y}, a_. x + b_. :> {a, b}]"
        ),
        "{{1, 0}, {2, 0}, {2, 3}, {1, 3}}"
    );
    assert_eq!(
        value(&k, "Cases[{x, x^2, 3 x^5}, c_. x^n_. :> {c, n}]"),
        "{{1, 1}, {1, 2}, {3, 5}}"
    );
}
