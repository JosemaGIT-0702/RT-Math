// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rtm_lang::Contexts;

use crate::kernel::Kernel;
use crate::testing::{failure, run};

/// The value of the last statement of `input`, printed briefly.
fn value(kernel: &Kernel, input: &str) -> String {
    let mut values = run(kernel, input).values;
    values.pop().unwrap_or_else(|| panic!("{input}: no value"))
}

/// The heads these tests use and their attributes, set up first.
const SETUP: &str = "
SetAttributes[fl, Flat]; SetAttributes[or, Orderless]; SetAttributes[li, Listable];
SetAttributes[flh, {Flat, HoldAll}]; SetAttributes[orh, {Orderless, HoldAll}];
SetAttributes[lih, {Listable, HoldAll}]; SetAttributes[flc, {Flat, HoldAllComplete}];
SetAttributes[orc, {Orderless, HoldAllComplete}]; SetAttributes[lic, {Listable, HoldAllComplete}];
SetAttributes[fo, {Flat, Orderless}]; SetAttributes[lo, {Listable, Orderless}];
SetAttributes[nf, NumericFunction]; SetAttributes[nfl, {NumericFunction, Listable}]
";

/// `(input, value)`, Mathematica's values with `(a; b)` for `1 + 1`.
const CASES: &[(&str, &str)] = &[
    // Flat.
    ("fl[a, fl[b, c], fl[fl[d]]]", "fl[a, b, c, d]"),
    ("fl[fl[a]]", "fl[a]"),
    ("fl[]", "fl[]"),
    ("fl[a, g[fl[b]]]", "fl[a, g[fl[b]]]"),
    ("flh[a, flh[b, (c; d)]]", "flh[a, b, c; d]"),
    ("flh[a, flh[b, flh[c]]]", "flh[a, b, c]"),
    ("flc[a, flc[b]]", "flc[a, flc[b]]"),
    ("fl[a, Sequence[fl[b], c]]", "fl[a, b, c]"),
    // Orderless (the canonical order, RFC 0002 deviation 9).
    ("or[c, b, a]", "or[a, b, c]"),
    ("or[c, a, 1, \"s\"]", "or[1, \"s\", a, c]"),
    ("orh[c, a, (b; d)]", "orh[a, c, b; d]"),
    ("orc[c, a]", "orc[c, a]"),
    ("fo[c, fo[b, a]]", "fo[a, b, c]"),
    // Listable.
    ("li[{a, b}, c]", "{li[a, c], li[b, c]}"),
    ("li[{a, b}, {c, d}]", "{li[a, c], li[b, d]}"),
    ("li[{{a, b}}]", "{{li[a], li[b]}}"),
    ("li[{}]", "{}"),
    ("li[a]", "li[a]"),
    ("li[{1, 2}, {3, 4}, 5]", "{li[1, 3, 5], li[2, 4, 5]}"),
    ("li[{a, b}, Sequence[{c, d}]]", "{li[a, c], li[b, d]}"),
    ("lih[{(a; b), c}]", "{lih[a; b], lih[c]}"),
    ("lic[{(a; b), c}]", "lic[{a; b, c}]"),
    ("lo[{b, a}, c]", "{lo[b, c], lo[a, c]}"),
    ("Attributes[{fl, or}]", "{{Flat}, {Orderless}}"),
    // Over associations.
    ("li[<|k -> 1, j -> 2|>]", "<|k -> li[1], j -> li[2]|>"),
    ("li[<|k -> 1|>, {a}]", "{<|k -> li[1, a]|>}"),
    ("li[<|k -> 1|>, <|k -> 2|>]", "<|k -> li[1, 2]|>"),
    ("li[<||>]", "<||>"),
    ("li[<|k -> {1, 2}|>]", "<|k -> {li[1], li[2]}|>"),
    ("li[{<|k -> 1|>, 2}]", "{<|k -> li[1]|>, li[2]}"),
    (
        "li[<|k -> 1|>, {a, b}]",
        "{<|k -> li[1, a]|>, <|k -> li[1, b]|>}",
    ),
    ("li[<|k :> (a; b)|>]", "<|k :> li[a; b]|>"),
    // Association, as Mathematica makes it.
    ("Association[a -> (b; c)]", "<|a -> c|>"),
    ("Association[a :> (b; c)]", "<|a :> (b; c)|>"),
    ("Association[(a; b) -> c]", "<|b -> c|>"),
    (
        "Association[{a -> 1, {b -> 2}}, c -> 3]",
        "<|a -> 1, b -> 2, c -> 3|>",
    ),
    ("Association[<|a -> 1|>, b -> 2]", "<|a -> 1, b -> 2|>"),
    ("Association[1, a -> 2]", "Association[1, a -> 2]"),
    ("Association[]", "<||>"),
    ("Association[a -> 1, a -> 2]", "<|a -> 2|>"),
    (
        "Association[Sequence[a -> 1, b -> 2]]",
        "<|a -> 1, b -> 2|>",
    ),
    (
        "Association[Unevaluated[a -> (b; c)]]",
        "Association[Unevaluated[a -> (b; c)]]",
    ),
    (
        "Hold[Association[a -> (b; c)]]",
        "Hold[Association[a -> (b; c)]]",
    ),
    ("Association[{}]", "<||>"),
];

#[test]
fn reshapes_as_mathematica() {
    let kernel = Kernel::start().unwrap();
    value(&kernel, SETUP);
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(input, expected)| {
            let got = value(&kernel, input);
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
fn threading_errors() {
    let kernel = Kernel::start().unwrap();
    value(&kernel, SETUP);
    // Mathematica's messages; the value is a Failure (deviation 15).
    assert_eq!(
        value(&kernel, "li[{a, b}, {c}]"),
        failure("Thread", "tdlen", "li[{a, b}, {c}]")
    );
    assert_eq!(
        value(&kernel, "li[{}, {a}]"),
        failure("Thread", "tdlen", "li[{}, {a}]")
    );
    assert_eq!(
        value(&kernel, "li[<|k -> 1, j -> 2|>, <|j -> 3, k -> 4|>]"),
        failure(
            "Association",
            "incmp",
            "<|k -> 1, j -> 2|>, <|j -> 3, k -> 4|>, li[<|k -> 1, j -> 2|>, <|j -> 3, k -> 4|>]"
        )
    );
    assert_eq!(
        value(&kernel, "li[<|k -> 1|>, <|j -> 2|>]"),
        failure(
            "Association",
            "incmp",
            "<|k -> 1|>, <|j -> 2|>, li[<|k -> 1|>, <|j -> 2|>]"
        )
    );
}

#[test]
fn failures_pass_through_numeric_functions() {
    let kernel = Kernel::start().unwrap();
    value(&kernel, SETUP);
    let one = failure("General", "unavail", "Integrate");
    // The failure is the value.
    assert_eq!(value(&kernel, "nf[a, Integrate[x]]"), one);
    // The same failure twice is one: here the same call, given as an
    // expression, so without locations.
    let twice = rtm_lang::parse("nf[Integrate[x], Integrate[x]]", &Contexts::default()).unwrap();
    assert_eq!(run(&kernel, twice).values, [one.as_str()]);
    // Written twice, the calls fail at two places: two failures.
    assert_eq!(
        value(&kernel, "nf[Integrate[x], Integrate[x]]"),
        format!("Failure[\"Multiple\", <|\"Failures\" -> {{{one}, {one}}}|>]")
    );
    // Different ones combine, flat.
    let two = failure("General", "unavail", "Limit");
    let three = failure("General", "unavail", "Series");
    assert_eq!(
        value(&kernel, "nf[Integrate[x], Limit[x]]"),
        format!("Failure[\"Multiple\", <|\"Failures\" -> {{{one}, {two}}}|>]")
    );
    assert_eq!(
        value(&kernel, "nf[nf[Integrate[x], Limit[x]], Series[x]]"),
        format!("Failure[\"Multiple\", <|\"Failures\" -> {{{one}, {two}, {three}}}|>]")
    );
    // Other heads keep them.
    assert_eq!(value(&kernel, "g[Limit[x]]"), format!("g[{two}]"));
    // Listable first: each element on its own.
    assert_eq!(
        value(&kernel, "nfl[{a, Limit[x]}]"),
        format!("{{nfl[a], {two}}}")
    );
}
