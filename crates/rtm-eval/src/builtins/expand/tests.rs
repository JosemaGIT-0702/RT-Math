// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::atomic::Ordering::Relaxed;

use proptest::collection::vec;
use proptest::prelude::*;

use super::poly::OFF;
use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Powers and products of sums.
    ("Expand[(a + b)^2]", "a^2 + 2*a*b + b^2"),
    ("Expand[(a + b + c)^2]", "a^2 + 2*a*b + b^2 + 2*a*c + 2*b*c + c^2"),
    ("Expand[x (a + b) (c + d)]", "a*c*x + b*c*x + a*d*x + b*d*x"),
    ("Expand[(a + b) (a - b)]", "a^2 - b^2"),
    ("Expand[(x + y)^3 (x - y)^2]", "x^5 + x^4*y - 2*x^3*y^2 - 2*x^2*y^3 + x*y^4 + y^5"),
    ("Expand[(x^2 + 1)^2 (x + 1)]", "1 + x + 2*x^2 + 2*x^3 + x^4 + x^5"),
    ("Expand[(a + b)^2 + (c + d)^2]", "a^2 + 2*a*b + b^2 + c^2 + 2*c*d + d^2"),
    ("Expand[((a + b)^2)^2]", "a^4 + 4*a^3*b + 6*a^2*b^2 + 4*a*b^3 + b^4"),
    ("Expand[(a + (b + c)^2)^2]", "a^2 + 2*a*b^2 + b^4 + 4*a*b*c + 4*b^3*c + 2*a*c^2 + 6*b^2*c^2 + 4*b*c^3 + c^4"),
    ("Expand[(a + b (c + d))^2]", "a^2 + 2*a*b*c + b^2*c^2 + 2*a*b*d + 2*b^2*c*d + b^2*d^2"),
    ("Expand[a (b + c (d + e))]", "a*b + a*c*d + a*c*e"),
    ("Expand[2 (a + b)]", "2*a + 2*b"),
    ("Expand[(1 + x)^2 - x^2 - 2 x - 1]", "0"),
    // Numbers.
    ("Expand[(1 + Sqrt[2])^2]", "3 + 2*Sqrt[2]"),
    ("Expand[(1. + x)^2]", "1. + 2.*x + x^2"),
    ("Expand[(x + I)^2]", "-1 + (2*I)*x + x^2"),
    ("Expand[(2 + 3 I + x)^2]", "(-5 + 12*I) + (4 + 6*I)*x + x^2"),
    // Rational powers keep their fractional part.
    ("Expand[(a + b)^(5/2)]", "a^2*Sqrt[a + b] + 2*a*b*Sqrt[a + b] + b^2*Sqrt[a + b]"),
    ("Expand[(a + b)^(7/3)]", "a^2*(a + b)^(1/3) + 2*a*b*(a + b)^(1/3) + b^2*(a + b)^(1/3)"),
    ("Expand[(a + b)^(3/2) c]", "a*Sqrt[a + b]*c + b*Sqrt[a + b]*c"),
    ("Expand[(a + b)^(1/2) (c + d)]", "Sqrt[a + b]*c + Sqrt[a + b]*d"),
    ("Expand[(a + b)^2 Sqrt[c + d]^3]", "a^2*c*Sqrt[c + d] + 2*a*b*c*Sqrt[c + d] + b^2*c*Sqrt[c + d] + a^2*d*Sqrt[c + d] + 2*a*b*d*Sqrt[c + d] + b^2*d*Sqrt[c + d]"),
    ("Expand[(a + (b + c)^2)^(3/2)]", "a*Sqrt[a + (b + c)^2] + b^2*Sqrt[a + (b + c)^2] + 2*b*c*Sqrt[a + (b + c)^2] + c^2*Sqrt[a + (b + c)^2]"),
    // What stays.
    ("Expand[(a + b)^-2]", "(a + b)^(-2)"),
    ("Expand[(a + b)^(-5/2)]", "(a + b)^(-5/2)"),
    ("Expand[(a + b)^(1/2)]", "Sqrt[a + b]"),
    ("Expand[(a + b)^n]", "(a + b)^n"),
    ("Expand[(a + b)^2.]", "(a + b)^2."),
    ("Expand[(a + b)^1.5]", "(a + b)^1.5"),
    ("Expand[f[(a + b)^2]]", "f[(a + b)^2]"),
    ("Expand[x^((a + b)^2)]", "x^(a + b)^2"),
    ("Expand[\"s\"]", "\"s\""),
    ("Expand[x]", "x"),
    ("Expand[<|a -> (x + y)^2|>]", "<|a -> (x + y)^2|>"),
    ("Expand[Hold[(a + b)^2]]", "Hold[(a + b)^2]"),
    ("Expand[x :> (a + b)^2]", "x :> (a + b)^2"),
    // Denominators.
    ("Expand[(a + b)^2/(c + d)^2]", "a^2/(c + d)^2 + (2*a*b)/(c + d)^2 + b^2/(c + d)^2"),
    ("Expand[(1 + x)^3/x]", "3 + x^(-1) + 3*x + x^2"),
    ("Expand[(1 + x)/(1 + y)]", "(1 + y)^(-1) + x/(1 + y)"),
    ("Expand[(a + b)/c]", "a/c + b/c"),
    ("Expand[a (b + c)/(d (e + f))]", "(a*b)/(d*(e + f)) + (a*c)/(d*(e + f))"),
    ("Expand[x^2 (x + 1)^2/(x (y + 1))]", "x/(1 + y) + (2*x^2)/(1 + y) + x^3/(1 + y)"),
    ("Expand[(a + b)^2 x^(c (d + e))]", "a^2*x^(c*(d + e)) + 2*a*b*x^(c*(d + e)) + b^2*x^(c*(d + e))"),
    // Threaded heads.
    ("Expand[{1, {(a + b)^2}}]", "{1, {a^2 + 2*a*b + b^2}}"),
    ("Expand[(a + b)^2 -> (c + d)^2]", "a^2 + 2*a*b + b^2 -> c^2 + 2*c*d + d^2"),
    // Parts free of a pattern stay.
    ("Expand[(a + b)^2, a]", "a^2 + 2*a*b + b^2"),
    ("Expand[(a + b)^2, x]", "(a + b)^2"),
    ("Expand[(a + b)^2, _Symbol]", "a^2 + 2*a*b + b^2"),
    ("Expand[(a + b)^2, a + b]", "a^2 + 2*a*b + b^2"),
    ("Expand[(a + b)^2 (c + d)^2, c]", "(a + b)^2*c^2 + 2*(a + b)^2*c*d + (a + b)^2*d^2"),
    ("Expand[(a + b)^2 (c + d)^2, c | d]", "(a + b)^2*c^2 + 2*(a + b)^2*c*d + (a + b)^2*d^2"),
    ("Expand[(a + b)^2 (c + d)^2, a | c]", "a^2*c^2 + 2*a*b*c^2 + b^2*c^2 + 2*a^2*c*d + 4*a*b*c*d + 2*b^2*c*d + a^2*d^2 + 2*a*b*d^2 + b^2*d^2"),
    ("Expand[(a + b)^2 (c + d), a]", "a^2*(c + d) + 2*a*b*(c + d) + b^2*(c + d)"),
    ("Expand[(a + b) (c + d)^2, c]", "(a + b)*c^2 + 2*(a + b)*c*d + (a + b)*d^2"),
    ("Expand[(a + b)^2 + (c + d)^2, c]", "(a + b)^2 + c^2 + 2*c*d + d^2"),
    ("Expand[(x + (a + b)^2)^2, x]", "(a + b)^4 + 2*(a + b)^2*x + x^2"),
    ("Expand[c (a + b)^2, c]", "(a + b)^2*c"),
    ("Expand[(a + b)^2 x, a]", "a^2*x + 2*a*b*x + b^2*x"),
    // Default options.
    ("Expand[(a + b)^2, Modulus -> 0]", "a^2 + 2*a*b + b^2"),
    ("Expand[(a + b)^2, Trig -> False]", "a^2 + 2*a*b + b^2"),
    ("Expand[(a + b)^2, a, Trig -> False]", "a^2 + 2*a*b + b^2"),
];

/// Input and Mathematica 15's result, with heads that are not available
/// yet: their calls fail before `Expand` sees them.
#[rustfmt::skip]
const LATER: &[(&str, &str)] = &[
    ("Expand[{(a + b)^2, x == (a + b)^2}]", "{a^2 + 2*a*b + b^2, x == a^2 + 2*a*b + b^2}"),
    ("Expand[(a + b)^2 != 0]", "a^2 + 2*a*b + b^2 != 0"),
    ("Expand[(x + y)^2 > 0]", "x^2 + 2*x*y + y^2 > 0"),
    ("Expand[(a + b)^2 <= 0]", "a^2 + 2*a*b + b^2 <= 0"),
    ("Expand[Inequality[(a + b)^2, Less, 0, Less, (c + d)^2]]", "Inequality[a^2 + 2*a*b + b^2, Less, 0, Less, c^2 + 2*c*d + d^2]"),
    ("Expand[(x + y)^2 && (a + b)^2]", "x^2 + 2*x*y + y^2 && a^2 + 2*a*b + b^2"),
    ("Expand[(a + b)^2 || c]", "a^2 + 2*a*b + b^2 || c"),
];

/// Input, RT-Math's result and Mathematica 15's.
#[rustfmt::skip]
const DEVIATIONS: &[(&str, &str, &str)] = &[
    // `-a*b` prints without parentheses (deviation 12).
    ("Expand[-(a + b) y]", "-a*y - b*y", "-(a*y) - b*y"),
];

#[test]
fn expand_as_in_mathematica() {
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

#[test]
#[ignore = "Equal, Unequal, the inequalities, And and Or are not available yet"]
fn expand_threads_over_relations() {
    let k = kernel(&[]);
    for &(input, expected) in LATER {
        assert_eq!(value(&k, input), expected, "{input}");
    }
}

#[test]
fn deviations() {
    let k = kernel(&[]);
    for &(input, ours, _) in DEVIATIONS {
        assert_eq!(value(&k, input), ours, "{input}");
    }
}

#[test]
fn bad_calls_fail() {
    let k = kernel(&[]);
    for (input, message) in [
        (
            "Expand[]",
            "Expand::argt: Expand called with 0 arguments; 1 or 2 arguments are expected.",
        ),
        (
            "Expand[1, 2, 3]",
            "Expand::nonopt: Options expected (instead of 3) beyond position 2 in \
             Expand[1, 2, 3]. An option must be a rule or a list of rules.",
        ),
        (
            "Expand[x, foo -> 1]",
            "Expand::optx: Unknown option foo in Expand[x, foo -> 1].",
        ),
        (
            "Expand[(a + b)^2, Modulus -> 2]",
            "General::unavail: Modulus -> 2 is not available in RT-Math yet.",
        ),
        (
            "Expand[(a + b)^2, Trig -> True]",
            "General::unavail: Trig -> True is not available in RT-Math yet.",
        ),
    ] {
        assert_eq!(messages(&k, input), [message], "{input}");
    }
}

/// The number of terms of `input`'s value, a sum of positive terms.
fn terms(k: &crate::Kernel, input: &str) -> usize {
    value(k, input).split(" + ").count()
}

/// The milestone (RFC 0007): the terms and their coefficients.
#[test]
fn powers_of_sums() {
    let k = kernel(&[]);
    assert_eq!(terms(&k, "Expand[(a + b)^20]"), 21);
    assert_eq!(terms(&k, "Expand[(a + b + c + d)^20]"), 1771);
    assert_eq!(terms(&k, "Expand[(a + b + c + d + e)^20]"), 10626);
    assert_eq!(
        value(&k, "Expand[(a + b)^20] /. {a -> 1, b -> 1}"),
        "1048576"
    );
    assert_eq!(
        value(
            &k,
            "Expand[(a + b + c + d + e)^20] /. {a -> 1, b -> 2, c -> 3, d -> 4, e -> 5}"
        ),
        format!("{}", 15u128.pow(20))
    );
    assert_eq!(
        value(&k, "Expand[(x - 1)^7 (x + 1)^7]"),
        value(&k, "Expand[(x^2 - 1)^7]")
    );
}

/// An expansion larger than `$MaxResultSize` fails before it is computed.
#[test]
fn expansions_beyond_max_result_size_fail() {
    let k = kernel(&["$MaxResultSize = 100000"]);
    assert_eq!(
        messages(&k, "Expand[(a + b + c + d + e)^20]"),
        [
            "General::maxsize: The result of Expand[(a + b + c + d + e)^20] would need \
             more than $MaxResultSize = 100000 bytes."
        ]
    );
    assert!(value(&k, "Expand[(a + b)^(10^30)]").starts_with("Failure[\"maxsize\""));
    assert!(value(&k, "Expand[(a + b)^100 (c + d)^100]").starts_with("Failure[\"maxsize\""));
    assert_eq!(terms(&k, "Expand[(a + b)^20]"), 21);
}

/// Held by the tests that turn the fast path off, so that they do not turn
/// it on under each other.
static TOGGLE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Definitions that could change a product send `Expand` the general way:
/// up-values of a factor or of numbers, values of `Times`, and `Times`
/// without `Orderless`.
#[test]
fn definitions_take_the_general_way() {
    let setups = [
        "a /: a b = q",
        "Unprotect[Times]; a b = q",
        "Unprotect[Times]; ClearAttributes[Times, Orderless]",
        "Unprotect[Integer]; Integer /: 2 a = q",
    ];
    let inputs = [
        "Expand[a (a + b)]",
        "Expand[(a + b) (b + a)]",
        "Expand[(2 + a)^2]",
        "Expand[(1 + a)^2]",
        "Expand[(b + c) (a + d)]",
    ];
    let _toggle = TOGGLE.lock().unwrap_or_else(|e| e.into_inner());
    for setup in setups {
        let k = kernel(&[setup]);
        for input in inputs {
            OFF.store(true, Relaxed);
            let general = value(&k, input);
            OFF.store(false, Relaxed);
            assert_eq!(value(&k, input), general, "{setup}: {input}");
        }
    }
    let k = kernel(&[setups[0]]);
    assert_eq!(value(&k, inputs[0]), "a^2 + q");
    let k = kernel(&[setups[1]]);
    assert_eq!(value(&k, inputs[1]), "a^2 + b^2 + 2*q");
    let k = kernel(&[setups[2]]);
    assert_eq!(value(&k, inputs[4]), "b*a + c*a + b*d + c*d");
    let k = kernel(&[setups[3]]);
    assert_eq!(value(&k, inputs[3]), "1 + a^2 + q");
}

/// A long expansion stops soon after an abort.
#[test]
fn aborts() {
    use std::time::{Duration, Instant};
    let k = kernel(&[]);
    let handle = k.abort_handle();
    let evaluation = k.evaluate("Expand[(a + b + c + d + e + f + g)^30];");
    std::thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    handle.abort();
    let values: Vec<rtm_core::Expr> = evaluation
        .filter_map(|event| match event {
            crate::kernel::Event::Result(e) => Some(e),
            _ => None,
        })
        .collect();
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    let [aborted] = values.as_slice() else {
        panic!("{values:?}")
    };
    assert!(aborted.is_symbol(rtm_core::system::DollarAborted));
}

/// The value of `input`, a single statement.
fn result(k: &crate::Kernel, input: &str) -> rtm_core::Expr {
    let mut values = k.evaluate(input).filter_map(|event| match event {
        crate::kernel::Event::Result(e) => Some(e),
        _ => None,
    });
    values.next().expect("a value")
}

/// Random sums, products and powers: of symbols and calls the fast path
/// takes, and of numbers and powers it leaves to the general way.
fn expression() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        Just("a"),
        Just("b"),
        Just("c"),
        Just("f[x]"),
        Just("f[a]"),
        Just("g[y]"),
        Just("z"),
        Just("2"),
        Just("-1"),
        Just("1/2"),
        Just("-3/4"),
        Just("I"),
        Just("a^-1"),
        Just("b^-2"),
        Just("2^x"),
        Just("0.5"),
        Just("Sqrt[2]"),
        Just("c^n"),
    ]
    .prop_map(String::from);
    leaf.prop_recursive(3, 24, 3, |inner| {
        prop_oneof![
            vec(inner.clone(), 2..4).prop_map(|v| format!("({})", v.join(" + "))),
            vec(inner.clone(), 2..4).prop_map(|v| format!("({})", v.join(" "))),
            (inner, 0u32..5).prop_map(|(e, n)| format!("({e})^{n}")),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The fast path gives what the general way gives, to the last
    /// argument.
    #[test]
    fn fast_path_agrees(e in expression()) {
        let _toggle = TOGGLE.lock().unwrap_or_else(|e| e.into_inner());
        let k = kernel(&[]);
        let input = format!("Expand[{e}]");
        OFF.store(true, Relaxed);
        let general = result(&k, &input);
        OFF.store(false, Relaxed);
        let fast = result(&k, &input);
        let ctx = rtm_lang::Contexts::default();
        prop_assert!(
            fast == general,
            "{}\nfast:    {}\ngeneral: {}",
            e,
            rtm_lang::full_form(&fast, &ctx),
            rtm_lang::full_form(&general, &ctx)
        );
    }
}
