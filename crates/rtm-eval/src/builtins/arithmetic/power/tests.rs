// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`. Roots of numbers that
/// are not numbers, and products of them, come in step 8b-2.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Arguments.
    ("Power[]", "1"),
    ("Power[x]", "x"),
    ("Power[x, y, z]", "x^y^z"),
    ("Sqrt[x]", "Sqrt[x]"),
    // Exponents 0 and 1, base 1.
    ("x^0", "1"),
    ("x^0.", "1."),
    ("x^1", "x"),
    ("x^1.", "x^1."),
    ("1^x", "1"),
    ("1.^x", "1."),
    ("1.^2", "1."),
    // Numbers.
    ("0^x", "0^x"),
    ("0^2", "0"),
    ("0^(1/2)", "0"),
    ("0^(1 + I)", "0"),
    ("0.^2", "0."),
    ("2^(-1)", "1/2"),
    ("2^100", "1267650600228229401496703205376"),
    ("(-1)^2", "1"),
    ("I^2", "-1"),
    ("I^3", "-I"),
    ("(1 + I)^2", "2*I"),
    ("(-1)^(1/2)", "I"),
    ("(-4)^(1/2)", "2*I"),
    ("(3 + 4 I)^(1/2)", "2 + I"),
    ("Sqrt[4]", "2"),
    ("8^(2/3)", "4"),
    ("(4/9)^(1/2)", "2/3"),
    ("Sqrt[2^200]", "1267650600228229401496703205376"),
    ("2.^(1/2)", "1.4142135623730951"),
    ("(-2.)^(1/2)", "0. + 1.4142135623730951*I"),
    ("x/2", "x/2"),
    ("-3/2", "-3/2"),
    // Powers of powers and of products.
    ("Sqrt[x]^2", "x"),
    ("Sqrt[x^2]", "Sqrt[x^2]"),
    ("(x^(1/2))^2", "x"),
    ("(x^a)^2", "x^(2*a)"),
    ("(x^a)^b", "(x^a)^b"),
    ("(x^2)^3", "x^6"),
    ("(x^2)^0.5", "(x^2)^0.5"),
    ("(x^0.5)^2", "x^1."),
    ("(x^2.)^2", "x^4."),
    ("(x^2)^2.", "(x^2)^2."),
    ("(x^2)^(-1)", "x^(-2)"),
    ("(x^(1/2))^(-2)", "x^(-1)"),
    ("(x^-1)^(1/2)", "Sqrt[x^(-1)]"),
    ("(x^a)^(1/2)", "Sqrt[x^a]"),
    ("((x^a)^b)^2", "(x^a)^(2*b)"),
    ("(x y)^2", "x^2*y^2"),
    ("(x y)^(1/2)", "Sqrt[x*y]"),
    ("(x y)^a", "(x*y)^a"),
    ("(x/y)^2", "x^2/y^2"),
    ("(x^2 y^3)^2", "x^4*y^6"),
    ("(-x)^2", "x^2"),
    ("(-x)^3", "-x^3"),
    ("(-x)^(1/2)", "Sqrt[-x]"),
    ("(-x)^a", "(-x)^a"),
    ("(2 x)^2", "4*x^2"),
    ("(-2 x)^3", "-8*x^3"),
    // Number factors out of other powers.
    ("(2 x)^(1/2)", "Sqrt[2]*Sqrt[x]"),
    ("(4 x)^(1/2)", "2*Sqrt[x]"),
    ("(x/4)^(1/2)", "Sqrt[x]/2"),
    ("(2 x)^a", "2^a*x^a"),
    ("(-2 x)^(1/2)", "Sqrt[2]*Sqrt[-x]"),
    ("(2 x y)^(1/2)", "Sqrt[2]*Sqrt[x*y]"),
    ("(2/x)^(1/2)", "Sqrt[2]*Sqrt[x^(-1)]"),
    ("(2 I x)^(1/2)", "Sqrt[2]*Sqrt[I*x]"),
    ("(I x)^(1/2)", "Sqrt[I*x]"),
    ("(2 x)^(-1/2)", "1/(Sqrt[2]*Sqrt[x])"),
    ("(2. x)^(1/2)", "1.4142135623730951*Sqrt[x]"),
    // Like factors.
    ("x^2.5 x", "x^3.5"),
    ("x^(1/2) x", "x^(3/2)"),
    ("Sqrt[x]/x", "1/Sqrt[x]"),
    ("x^(1/2) x^(1/2)", "x"),
    ("x^a/x^a", "1"),
    ("2^x 3^y", "2^x*3^y"),
    // Infinities.
    ("Infinity^2", "Infinity"),
    ("Infinity^(-1)", "0"),
    ("Infinity^(1/2)", "Infinity"),
    ("Infinity^(2/3)", "Infinity"),
    ("(-Infinity)^2", "Infinity"),
    ("(-Infinity)^3", "-Infinity"),
    ("(-Infinity)^(-1)", "0"),
    ("(-Infinity)^(1/2)", "DirectedInfinity[I]"),
    ("DirectedInfinity[I]^2", "-Infinity"),
    ("Infinity^(-Infinity)", "0"),
    ("1/Infinity", "0"),
    ("x/Infinity", "0"),
    ("2^Infinity", "Infinity"),
    ("2.^Infinity", "Infinity"),
    ("2^Infinity x", "x*Infinity"),
    ("(1/2)^Infinity", "0"),
    ("0.5^Infinity", "0"),
    ("(-1/2)^Infinity", "0"),
    ("(I/2)^Infinity", "0"),
    ("0^Infinity", "0"),
    ("2^(-Infinity)", "0"),
    ("(1/2)^(-Infinity)", "Infinity"),
];

#[test]
fn powers_as_in_mathematica() {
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

/// Undefined powers are failures (RFC 0002, deviation 4), with
/// Mathematica's messages; where Mathematica gives `ComplexInfinity`
/// without one, RT-Math says `Power::infy`. Message parameters print in
/// `InputForm`, where Mathematica's messages show `0^(-1)` as `1/0`.
#[test]
fn undefined_powers_fail() {
    let k = kernel(&[]);
    let infy = |e: &str| format!("Power::infy: Infinite expression {e} encountered.");
    let power_indet = |e: &str| format!("Power::indet: Indeterminate expression {e} encountered.");
    let indet = |e: &str| format!("Infinity::indet: Indeterminate expression {e} encountered.");
    for (input, message) in [
        ("1/0", infy("0^(-1)")),
        ("0^(-1/2)", infy("1/Sqrt[0]")),
        ("0.^(-1)", infy("0.^(-1)")),
        ("0^0", power_indet("0^0")),
        ("0.^0", power_indet("0.^0")),
        ("0^I", power_indet("0^I")),
        ("Infinity^0", indet("Infinity^0")),
        ("Infinity^I", indet("Infinity^I")),
        ("Infinity^x", indet("Infinity^x")),
        ("x^Infinity", indet("x^Infinity")),
        ("x^(-Infinity)", indet("x^(-Infinity)")),
        ("1^Infinity", indet("1^Infinity")),
        ("1.^Infinity", indet("1.^Infinity")),
        ("I^Infinity", indet("I^Infinity")),
        ("2^(I Infinity)", indet("2^DirectedInfinity[I]")),
        ("Infinity^Infinity", infy("Infinity^Infinity")),
        ("(-2)^Infinity", infy("(-2)^Infinity")),
        ("(1 + I)^Infinity", infy("(1 + I)^Infinity")),
        ("0^(-Infinity)", infy("0^(-Infinity)")),
        (
            "Sqrt[]",
            "Sqrt::argx: Sqrt called with 0 arguments; 1 argument is expected.".to_owned(),
        ),
        (
            "Sqrt[1, 2]",
            "Sqrt::argx: Sqrt called with 2 arguments; 1 argument is expected.".to_owned(),
        ),
    ] {
        assert_eq!(messages(&k, input), [message.as_str()], "{input}");
        assert!(value(&k, input).starts_with("Failure["), "{input}");
    }
}

/// An exact power larger than `$MaxResultSize` fails before it is
/// computed.
#[test]
fn powers_beyond_max_result_size_fail() {
    let k = kernel(&[]);
    assert_eq!(value(&k, "$MaxResultSize"), "2147483648");
    assert_eq!(
        messages(&k, "2^(2^40)"),
        [
            "General::maxsize: The result of 2^1099511627776 would need more than \
          $MaxResultSize = 2147483648 bytes."
        ]
    );
    let k = kernel(&["$MaxResultSize = 100"]);
    assert!(value(&k, "2^1000").starts_with("Failure[\"maxsize\""));
    assert!(value(&k, "(2/3)^1000").starts_with("Failure[\"maxsize\""));
    assert!(value(&k, "(1 + I)^2000").starts_with("Failure[\"maxsize\""));
    assert_eq!(
        value(
            &k,
            "MatchQ[{2^500, (-1)^(10^30), 2.^1000}, {_Integer, 1, _Real}]"
        ),
        "True"
    );
}

/// Powers of numbers that are not numbers, and powers of them: input and
/// Mathematica 15's result in `InputForm` (see `roots.rs`), but for the
/// parentheses Mathematica puts around a product after a minus sign
/// (RFC 0002, deviation 12).
#[rustfmt::skip]
const ROOTS: &[(&str, &str)] = &[
    ("8^(1/2)", "2*Sqrt[2]"),
    ("12^(1/2)", "2*Sqrt[3]"),
    ("12^(1/3)", "2^(2/3)*3^(1/3)"),
    ("4^(1/3)", "2^(2/3)"),
    ("72^(1/2)", "6*Sqrt[2]"),
    ("2^(3/2)", "2*Sqrt[2]"),
    ("2^(-3/2)", "1/(2*Sqrt[2])"),
    ("18^(3/2)", "54*Sqrt[2]"),
    ("(1/8)^(1/2)", "1/(2*Sqrt[2])"),
    ("(2/3)^(1/2)", "Sqrt[2/3]"),
    ("(8/3)^(1/2)", "2*Sqrt[2/3]"),
    ("(3/8)^(1/2)", "Sqrt[3/2]/2"),
    ("(4/3)^(1/2)", "2/Sqrt[3]"),
    ("(2/9)^(1/2)", "Sqrt[2]/3"),
    ("(9/2)^(1/2)", "3/Sqrt[2]"),
    ("(1/2)^(1/2)", "1/Sqrt[2]"),
    ("(1/2)^(3/2)", "1/(2*Sqrt[2])"),
    ("(12/5)^(1/3)", "(3/5)^(1/3)*2^(2/3)"),
    ("(1/4)^(1/3)", "2^(-2/3)"),
    ("(27/4)^(1/2)", "(3*Sqrt[3])/2"),
    ("(1/2)^(-1/2)", "Sqrt[2]"),
    ("12^(1/4)", "Sqrt[2]*3^(1/4)"),
    ("48^(1/4)", "2*3^(1/4)"),
    ("30^(1/2)", "Sqrt[30]"),
    ("(1/1024)^(1/10)", "1/2"),
    ("1024^(-1/10)", "1/2"),
    ("(1/3)^(-1/2)", "Sqrt[3]"),
    ("(3/2)^(-1/2)", "Sqrt[2/3]"),
    ("6^(-1/2)", "1/Sqrt[6]"),
    ("Sqrt[(2^61 - 1)^2 3]", "2305843009213693951*Sqrt[3]"),
    ("Sqrt[(2^89 - 1)^2 (2^61 - 1)]", "Sqrt[883423532389192164408524862300491657912235430771600285848351331447734271]"),
    ("Sqrt[2^200 + 1]", "Sqrt[1606938044258990275541962092341162602522202993782792835301377]"),
    ("Sqrt[1000003^2 5]", "1000003*Sqrt[5]"),
    ("Sqrt[10000019^2 5]", "10000019*Sqrt[5]"),
    ("Sqrt[65537^2 3]", "65537*Sqrt[3]"),
    ("Sqrt[65537^3 9]", "196611*Sqrt[65537]"),
    ("Sqrt[65537^2 65539^2 3]", "4295229443*Sqrt[3]"),
    ("(65537^3 2)^(1/3)", "65537*2^(1/3)"),
    ("Sqrt[3 (2^61 - 1)^2 65537^2]", "151118033294837860466687*Sqrt[3]"),
    ("Sqrt[(2^61 - 1)^3]", "2305843009213693951*Sqrt[2305843009213693951]"),
    ("Sqrt[65537^2 3 (2^61 - 1)]", "Sqrt[29711467644131366584215797757]"),
    ("(-1)^(1/3)", "(-1)^(1/3)"),
    ("(-1)^(2/3)", "(-1)^(2/3)"),
    ("(-1)^(4/3)", "-(-1)^(1/3)"),
    ("(-1)^(-1/3)", "-(-1)^(2/3)"),
    ("(-1)^(3/2)", "-I"),
    ("(-1)^(5/4)", "-(-1)^(1/4)"),
    ("(-1)^(-1/2)", "-I"),
    ("(-1)^(7/3)", "(-1)^(1/3)"),
    ("(-1)^(-5/3)", "(-1)^(1/3)"),
    ("(-1)^(2/4)", "I"),
    ("(-1)^(10^30 + 1/3)", "(-1)^(1/3)"),
    ("(-2)^(1/2)", "I*Sqrt[2]"),
    ("(-8)^(1/3)", "2*(-1)^(1/3)"),
    ("(-3)^(1/3)", "(-3)^(1/3)"),
    ("(-1/8)^(1/3)", "(-1)^(1/3)/2"),
    ("(-2)^(3/2)", "(-2*I)*Sqrt[2]"),
    ("(-4)^(3/2)", "-8*I"),
    ("(-2)^(-1/2)", "(-I)/Sqrt[2]"),
    ("(-1/2)^(1/2)", "I/Sqrt[2]"),
    ("(-2/3)^(1/2)", "I*Sqrt[2/3]"),
    ("(-4)^(1/4)", "(-1)^(1/4)*Sqrt[2]"),
    ("(-27)^(2/3)", "9*(-1)^(2/3)"),
    ("(-2)^(2/3)", "(-2)^(2/3)"),
    ("(-1/2)^(1/3)", "(-1/2)^(1/3)"),
    ("(-4/9)^(1/2)", "(2*I)/3"),
    ("(-1/3)^(-1/2)", "(-I)*Sqrt[3]"),
    ("Sqrt[-1/4]", "I/2"),
    ("Sqrt[-12/5]", "(2*I)*Sqrt[3/5]"),
    ("(-2)^(-1/3)", "-(-1)^(2/3)/2^(1/3)"), // Mathematica: -((-1)^(2/3)/2^(1/3))
    ("(-2)^(-2/3)", "-(-1)^(1/3)/2^(2/3)"),
    ("(-3)^(4/3)", "-3*(-3)^(1/3)"),
    ("(-2)^(5/3)", "-2*(-2)^(2/3)"),
    ("(-8)^(4/3)", "-16*(-1)^(1/3)"),
    ("(-8)^(-1/3)", "-1/2*(-1)^(2/3)"),
    ("(-4)^(-1/4)", "-(-1)^(3/4)/Sqrt[2]"),
    ("(-1/8)^(-1/3)", "-2*(-1)^(2/3)"),
    ("(-12)^(1/3)", "(-3)^(1/3)*2^(2/3)"),
    ("(-12)^(1/2)", "(2*I)*Sqrt[3]"),
    ("(-2)^(3/4)", "(-2)^(3/4)"),
    ("(-16)^(1/4)", "2*(-1)^(1/4)"),
    ("I^(1/2)", "(-1)^(1/4)"),
    ("I^(1/3)", "(-1)^(1/6)"),
    ("(-I)^(1/2)", "-(-1)^(3/4)"),
    ("(-I)^(1/3)", "-(-1)^(5/6)"),
    ("I^(-1/2)", "-(-1)^(3/4)"),
    ("(2 I)^(1/2)", "1 + I"),
    ("(2 I)^(1/3)", "(-1)^(1/6)*2^(1/3)"),
    ("I^(2/3)", "(-1)^(1/3)"),
    ("I^(4/3)", "(-1)^(2/3)"),
    ("(-I)^(2/3)", "-(-1)^(2/3)"),
    ("I^(3/2)", "(-1)^(3/4)"),
    ("(2 I)^(1/4)", "(-1)^(1/8)*2^(1/4)"),
    ("(-2 I)^(1/3)", "-(-1)^(5/6)*2^(1/3)"),
    ("(-4 I)^(1/2)", "-2*(-1)^(3/4)"),
    ("(I/2)^(1/3)", "(-1)^(1/6)/2^(1/3)"),
    ("(2 I)^(3/2)", "-2 + 2*I"),
    ("(-2 I)^(1/2)", "1 - I"),
    ("(4 I)^(1/3)", "(-1)^(1/6)*2^(2/3)"),
    ("(-8 I)^(1/3)", "-2*(-1)^(5/6)"),
    ("(I/4)^(1/2)", "(-1)^(1/4)/2"),
    ("(3 I)^(1/2)", "(-1)^(1/4)*Sqrt[3]"),
    ("(9 + 12 I)^(1/2)", "(2 + I)*Sqrt[3]"),
    ("(6 + 8 I)^(1/2)", "(2 + I)*Sqrt[2]"),
    ("(3 + 4 I)^(1/3)", "(3 + 4*I)^(1/3)"),
    ("(2 + 11 I)^(1/3)", "2 + I"),
    ("(2 + 11 I)^(2/3)", "3 + 4*I"),
    ("(4 + 22 I)^(1/3)", "(2 + I)*2^(1/3)"),
    ("(-2 - 11 I)^(1/3)", "(-2 - 11*I)^(1/3)"),
    ("(2 - 11 I)^(1/3)", "2 - I"),
    ("(-3 - 4 I)^(1/2)", "1 - 2*I"),
    ("(3/25 + 4 I/25)^(1/2)", "2/5 + I/5"),
    ("((2 + 11 I)/8)^(1/3)", "1 + I/2"),
    ("(2 + 11 I)^(-1/3)", "2/5 - I/5"),
    ("(1 + I)^(1/2)", "Sqrt[1 + I]"),
    ("(1/2 + I/2)^(1/2)", "Sqrt[1/2 + I/2]"),
    ("(6 + 8 I)^(1/3)", "(6 + 8*I)^(1/3)"),
    ("(8 (3 + 4 I))^(1/3)", "2*(3 + 4*I)^(1/3)"),
    ("(3 (2 + 11 I))^(1/3)", "(2 + I)*3^(1/3)"),
    ("(-6 - 8 I)^(1/2)", "(1 - 2*I)*Sqrt[2]"),
    ("(-9 - 12 I)^(1/2)", "(1 - 2*I)*Sqrt[3]"),
    ("(2 (1 + I))^(1/2)", "Sqrt[2 + 2*I]"),
    ("(4 (1 + I))^(1/2)", "2*Sqrt[1 + I]"),
    ("(-1 - I)^(1/2)", "Sqrt[-1 - I]"),
    ("(1 - I)^(1/3)", "(1 - I)^(1/3)"),
    ("(3 + 4 I)^(3/2)", "2 + 11*I"),
    ("(3 + 4 I)^(-1/2)", "2/5 - I/5"),
    ("((3 + 4 I)/2)^(1/2)", "(2 + I)/Sqrt[2]"),
    ("(1/2 + 2 I)^(1/2)", "Sqrt[1/2 + 2*I]"),
    ("(12 (1 + I))^(1/2)", "2*Sqrt[3 + 3*I]"),
    ("(8 (1 + I))^(1/2)", "2*Sqrt[2 + 2*I]"),
    ("(4 (1 + I))^(3/2)", "8*(1 + I)^(3/2)"),
    ("(1 + I)^(3/2)", "(1 + I)^(3/2)"),
    ("(2 + 2 I)^(-1/2)", "1/Sqrt[2 + 2*I]"),
    ("(1 + I)^(-1/2)", "1/Sqrt[1 + I]"),
    ("(6 + 8 I)^(-1/2)", "(2/5 - I/5)/Sqrt[2]"),
    ("(6 + 8 I)^(3/2)", "(4 + 22*I)*Sqrt[2]"),
    ("(2 + 11 I)^(4/3)", "-7 + 24*I"),
    ("(2 + 11 I)^(1/6)", "(2 + 11*I)^(1/6)"),
    ("(-7 + 24 I)^(1/4)", "2 + I"),
    ("(-3 + 4 I)^(1/2)", "1 + 2*I"),
    ("(3 - 4 I)^(1/2)", "2 - I"),
    ("(-3 + 4 I)^(1/4)", "(-3 + 4*I)^(1/4)"),
    ("(2^(1/2))^(1/2)", "2^(1/4)"),
    ("Sqrt[2]^3", "2*Sqrt[2]"),
    ("(2^(1/2))^(1/3)", "2^(1/6)"),
    ("(2^(1/3))^(1/2)", "2^(1/6)"),
    ("(2^x)^(1/2)", "Sqrt[2^x]"),
    ("((-1)^(1/3))^(1/2)", "(-1)^(1/6)"),
    ("(2^(1/2))^x", "2^(x/2)"),
    ("(2^(2/3))^(3/2)", "2"),
    ("(4^(1/3))^(3/2)", "2"),
    ("((-1)^(1/3))^3", "-1"),
    ("((-1)^(2/3))^(1/2)", "(-1)^(1/3)"),
    ("((-1)^(2/3))^(3/2)", "-1"),
    ("((-2)^(2/3))^(1/2)", "(-2)^(1/3)"),
    ("((-2)^(2/3))^(3/2)", "-2"),
    ("((-2)^(1/3))^x", "(-2)^(x/3)"),
    ("(2^(1/2))^(-1)", "1/Sqrt[2]"),
    ("(2^(2/3))^x", "2^((2*x)/3)"),
    ("((1/2)^(1/3))^x", "2^(-1/3*x)"),
    ("(2^(1/3))^(3/2)", "Sqrt[2]"),
    ("(3^(1/2))^(1/2)", "3^(1/4)"),
    ("((2/3)^(1/2))^(1/2)", "(2/3)^(1/4)"),
    ("((-1)^(1/3))^x", "(-1)^(x/3)"),
    ("(Sqrt[2] x)^(1/2)", "2^(1/4)*Sqrt[x]"),
    ("((1/2) x)^(1/2)", "Sqrt[x]/Sqrt[2]"),
];

#[test]
fn roots_as_in_mathematica() {
    let k = kernel(&[]);
    let wrong: Vec<String> = ROOTS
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
    // The integer part of a huge exponent is checked first.
    assert!(value(&k, "2^(10^30 + 1/2)").starts_with("Failure[\"maxsize\""));
}
