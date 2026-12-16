// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`, for inputs whose
/// sums and products print in the same order in both until RT-Math prints
/// in the user order (step 8c).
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
    ("Infinity + (-Infinity) x", "Infinity + x*-Infinity"),
    // Listable.
    ("{1, 2} + 1", "{2, 3}"),
    ("{a, b} {c, d}", "{a*c, b*d}"),
];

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
