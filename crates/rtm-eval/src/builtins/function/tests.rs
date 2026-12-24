// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{failure, kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Named parameters: the first arguments, the others left out.
    ("Function[x, x^2][3]", "9"),
    ("Function[{x, y}, x + y][1, 2]", "3"),
    ("Function[x, x][1, 2]", "1"),
    ("Function[x, x][a][b]", "a[b]"),
    ("Function[x, x][Sequence[1, 2]]", "1"),
    ("Function[{x, y}, {x, y}][Sequence[1, 2]]", "{1, 2}"),
    ("Function[x, Hold[x]][1 + 1]", "Hold[2]"),
    ("Function[u, Hold[u]][Unevaluated[1 + 1]]", "Hold[1 + 1]"),
    ("Function[x, # + x][1]", "1 + #1"),
    // Scoping constructs inside: shadowing and renaming.
    ("Function[x, Function[x, x]][1]", "Function[x, x]"),
    ("Function[x, {x, Function[x, x]}][1]", "{1, Function[x, x]}"),
    ("Function[x, Function[{x, y}, x]][1]", "Function[{x, y}, x]"),
    ("Function[x, Function[y, x + y]][1]", "Function[y$, 1 + y$]"),
    ("Function[x, Function[y, x + y]][y]", "Function[y$, y + y$]"),
    ("Function[x, Function[y, 1]][y]", "Function[y, 1]"),
    ("Function[x, Hold[Module[{y}, x + y]]][y]", "Hold[Module[{y$}, y + y$]]"),
    ("Function[x, Hold[y_ :> x + y]][y]", "Hold[y$_ :> y + y$]"),
    ("Function[x, Hold[Block[{y}, x + y]]][y]", "Hold[Block[{y}, y + y]]"),
    ("Function[x, Hold[With[{x = x}, x]]][1]", "Hold[With[{x = 1}, x]]"),
    ("Function[x, Hold[Module[{x = x}, x]]][1]", "Hold[Module[{x = 1}, x]]"),
    // Slots.
    ("(#^2 &)[3]", "9"),
    ("(# + #2 &)[1, 2, 3]", "3"),
    ("(#2 &)[a, b, c]", "b"),
    ("(f[##] &)[1, 2, 3]", "f[1, 2, 3]"),
    ("(f[##2] &)[1, 2, 3]", "f[2, 3]"),
    ("(f[##4] &)[1, 2, 3]", "f[]"),
    ("(f[#, ##] &)[1, 2]", "f[1, 1, 2]"),
    ("(HoldComplete[##] &)[1, 2]", "HoldComplete[1, 2]"),
    ("(#0 &)[1]", "#0 &"),
    ("(#1 &)[Sequence[1, 2]]", "1"),
    ("(#a &)[<|\"a\" -> 1|>]", "1"),
    ("(#name &)[<|\"name\" -> 1|>, 2]", "1"),
    ("(# &)[a][b]", "a[b]"),
    ("Function[Null, # + 1][1]", "2"),
    // Slots belong to the innermost slot function.
    ("(# + (# &)[2] &)[1]", "3"),
    ("(Function[x, x + #] &)[1]", "Function[x, x + 1]"),
    ("(Function[x, x + #] &)[x]", "Function[x, x + x]"),
    ("Function[x, (x + # &)][#]", "#1 + #1 &"),
    // Attributes.
    ("Function[x, x, HoldAll][1 + 1]", "2"),
    ("Function[Null, Hold[#], HoldAll][1 + 1]", "Hold[1 + 1]"),
    ("Function[x, x^2, Listable][{1, 2}]", "{1, 4}"),
    ("Function[{x, y}, x + y, Listable][{1, 2}, {3, 4}]", "{4, 6}"),
    ("Function[x, x, {HoldAll}][1 + 1]", "2"),
    ("Function[x, HoldComplete[x], HoldAllComplete][Sequence[1, 2]]", "HoldComplete[Sequence[1, 2]]"),
    ("Function[x, {x}, SequenceHold][Sequence[1, 2]]", "{1, 2}"),
    ("Attributes[Function]", "{HoldAll, Protected}"),
    // As a value.
    ("f = Function[x, x + 1]; f[2]", "3"),
];

#[test]
fn functions_apply_as_in_mathematica() {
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

/// Mathematica's messages; where it leaves the call or the body with an
/// unfilled slot, RT-Math fails (RFC 0002, deviation 15).
#[test]
fn malformed_functions_and_calls_fail() {
    let k = kernel(&[]);
    for (input, expected) in [
        (
            "Function[]",
            failure("Function", "argb", "Function, 0, 1, 3"),
        ),
        (
            "Function[x, x, y, z]",
            failure("Function", "argb", "Function, 4, 1, 3"),
        ),
        (
            "Function[1, 2]",
            failure("Function", "flpar", "1, Function[1, 2]"),
        ),
        (
            "Function[{x, 1}, 2]",
            failure("Function", "flpar", "{x, 1}, Function[{x, 1}, 2]"),
        ),
        (
            "Function[{x, x}, x]",
            failure("Function", "fdup", "x, {x, x}"),
        ),
        ("Function[x, x, foo]", failure("Attributes", "attnf", "foo")),
        (
            "Function[{x, y}, x + y][1]",
            failure("Function", "fpct", "{x, y}, Function[{x, y}, x + y][1]"),
        ),
        (
            "Function[x, x][]",
            failure("Function", "fpct", "{x}, Function[x, x][]"),
        ),
        ("(# &)[]", failure("Function", "slotn", "1, #1 &, (#1 &)[]")),
        (
            "(#2 &)[1]",
            failure("Function", "slotn", "2, #2 &, (#2 &)[1]"),
        ),
        (
            "(#a &)[<|\"b\" -> 1|>]",
            failure("Function", "slota", "\"a\", #a &, <|\"b\" -> 1|>"),
        ),
        (
            "(#a &)[1]",
            failure("Function", "slot1", "#a, #a &, (#a &)[1]"),
        ),
        (
            "(Slot[-1] &)[1]",
            failure("Function", "slot", "Slot[-1], Slot[-1] &"),
        ),
        (
            "(f[##0] &)[1, 2]",
            failure("Function", "slotp", "##0, f[##0] &"),
        ),
        (
            "(f[##5] &)[1, 2, 3]",
            failure("Function", "slots", "5, f[##5] &, (f[##5] &)[1, 2, 3]"),
        ),
    ] {
        assert_eq!(value(&k, input), expected, "{input}");
        assert_eq!(messages(&k, input).len(), 1, "{input}");
    }
    // A malformed function fails once: its call keeps the failure as head.
    assert_eq!(messages(&k, "Function[][1]").len(), 1);
}

/// A function calling itself through `#0` stops at `$IterationLimit`, as in
/// Mathematica.
#[test]
fn recursion_through_the_function_itself_stops() {
    let k = kernel(&[]);
    assert!(value(&k, "(#0[] &)[]").starts_with("Failure[\"itlim\""));
}
