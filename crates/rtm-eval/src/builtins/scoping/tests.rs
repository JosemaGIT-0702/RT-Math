// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{failure, kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Values: given with `=`, evaluated first; with `:=`, as they are.
    ("With[{x = 1}, Hold[x + y]]", "Hold[1 + y]"),
    ("With[{x = 1 + 1}, Hold[x]]", "Hold[2]"),
    ("With[{x := 1 + 1}, Hold[x]]", "Hold[1 + 1]"),
    ("With[{x = 1, y := x}, Hold[y]]", "Hold[x]"),
    ("With[{x = 2}, x^2]", "4"),
    ("With[{}, 1 + 1]", "2"),
    ("With[{x = 1}, x; 2]", "2"),
    ("With[{g = Function[x, x + 1]}, g[1]]", "2"),
    // Each value goes in as it is.
    ("With[{x = Sequence[1, 2]}, Hold[f[x]]]", "Hold[f[Sequence[1, 2]]]"),
    ("With[{x = Sequence[]}, Hold[f[x]]]", "Hold[f[Sequence[]]]"),
    ("With[{x = Unevaluated[1 + 1]}, Hold[x]]", "Hold[Unevaluated[1 + 1]]"),
    // Everywhere the variable is free: heads, pattern names, assignments.
    ("With[{x = 1}, Hold[x[x]]]", "Hold[1[1]]"),
    ("With[{x = 1}, Hold[Pattern[x, _]]]", "Hold[Pattern[1, _]]"),
    ("With[{Sin = 1}, Hold[Sin]]", "Hold[1]"),
    ("With[{x = 1}, Hold[{x -> x, x :> x}]]", "Hold[{1 -> 1, 1 :> 1}]"),
    ("With[{x = 1}, Hold[x = 2]]", "Hold[1 = 2]"),
    ("With[{x = 1}, Hold[x[a_] := 2]]", "Hold[1[a_] := 2]"),
    ("With[{x = 1}, Hold[# + x &]]", "Hold[#1 + 1 &]"),
    // Values are not evaluated with the others in view.
    ("With[{x = 1, y = x}, Hold[y]]", "Hold[x]"),
    // Several lists are nested `With`s.
    ("With[{x = 1}, {y = x}, Hold[y]]", "Hold[1]"),
    ("With[{x = 1}, {y = x + 1}, {z = y + x}, Hold[z]]", "Hold[3]"),
    ("With[{x = 1}, {x = 2}, Hold[x]]", "Hold[2]"),
    // Scoping constructs inside: shadowing.
    ("With[{x = 1}, Hold[Function[x, x]]]", "Hold[Function[x, x]]"),
    ("With[{x = 1}, Hold[Module[{x}, x]]]", "Hold[Module[{x}, x]]"),
    ("With[{x = 1}, Hold[x_ -> x]]", "Hold[x_ -> x]"),
    ("With[{x = 1}, Hold[x_ /; x > 0 -> x]]", "Hold[x_ /; x > 0 -> x]"),
    ("With[{x = 1}, Hold[{x_ -> x, x}]]", "Hold[{x_ -> x, 1}]"),
    ("With[{x = 1}, Hold[Function[x, x][x]]]", "Hold[Function[x, x][1]]"),
    // ... but not in initial values or the rest of the left side of a rule.
    ("With[{x = 1}, Hold[With[{x = x}, x]]]", "Hold[With[{x = 1}, x]]"),
    ("With[{x = 1}, Hold[With[{x := x}, x]]]", "Hold[With[{x := 1}, x]]"),
    ("With[{x = 1}, Hold[Module[{x = x}, x]]]", "Hold[Module[{x = 1}, x]]"),
    ("With[{x = 1}, Hold[f[x_, x] -> 2]]", "Hold[f[x_, 1] -> 2]"),
    ("With[{x = 1}, Hold[f[y_:x] -> y]]", "Hold[f[y_:1] -> y]"),
    // Renaming, where the body has a variable free.
    ("With[{x = y}, Hold[Function[y, x + y]]]", "Hold[Function[y$, y + y$]]"),
    ("With[{x = 1}, Hold[a_ -> x + a]]", "Hold[a$_ -> 1 + a$]"),
    ("With[{x = y}, Hold[Module[{y}, x + y]]]", "Hold[Module[{y$}, y + y$]]"),
    ("With[{x = y}, Hold[With[{y = 2}, x + y]]]", "Hold[With[{y$ = 2}, y + y$]]"),
    ("With[{x = y}, Hold[y_ :> x]]", "Hold[y$_ :> y]"),
    ("With[{x = y}, Hold[f[y_] := x]]", "Hold[f[y$_] := y]"),
    ("With[{x = y}, Hold[f[y_, y] :> x]]", "Hold[f[y$_, y] :> y]"),
    ("With[{x = y}, Hold[With[{y = y}, x + y]]]", "Hold[With[{y$ = y}, y + y$]]"),
    ("With[{x = y}, Hold[With[{y = x}, y]]]", "Hold[With[{y = y}, y]]"),
    ("With[{x = y}, Hold[Module[{y, z = y}, x]]]", "Hold[Module[{y$, z$ = y}, y]]"),
    ("With[{x = y}, Hold[Function[y, x, HoldAll]]]", "Hold[Function[y$, y, HoldAll]]"),
    ("With[{x = 1}, Hold[Function[y, Function[x, x]]]]", "Hold[Function[y, Function[x, x]]]"),
    ("With[{x = 1}, Hold[Function[y, With[{z = x}, z]]]]", "Hold[Function[y$, With[{z = 1}, z]]]"),
    ("With[{x = 1}, Hold[Function[y, x + Function[z, y + z]]]]", "Hold[Function[y$, 1 + Function[z$, y$ + z$]]]"),
    ("With[{x = y}, Hold[With[{y = 1}, {z = y}, x + z]]]", "Hold[With[{y$ = 1}, {z$ = y$}, y + z$]]"),
    ("With[{x = 1}, Hold[With[{y = 1}, {z = x}, z + y]]]", "Hold[With[{y$ = 1}, {z$ = 1}, z$ + y$]]"),
    ("With[{x = y}, Hold[With[{y = 1}, {y = 2}, x + y]]]", "Hold[With[{y$ = 1}, {y$ = 2}, y + y$]]"),
    // `Block` is not a scoping construct here.
    ("With[{x = y}, Hold[Block[{y}, x + y]]]", "Hold[Block[{y}, y + y]]"),
    ("Attributes[With]", "{HoldAll, Protected}"),
];

#[test]
fn with_substitutes_as_in_mathematica() {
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

/// Mathematica's messages; where it leaves the `With` as it is, RT-Math
/// fails (RFC 0002, deviation 15).
#[test]
fn malformed_lists_of_variables_fail() {
    let k = kernel(&[]);
    for (input, expected) in [
        ("With[]", failure("With", "argm", "With, 0, 2")),
        ("With[{x = 1}]", failure("With", "argmu", "With, 2")),
        ("With[x, x]", failure("With", "lvlist", "x")),
        ("With[{x}, x]", failure("With", "lvws", "x, {x}")),
        ("With[{f[x]}, 2]", failure("With", "lvws", "f[x], {f[x]}")),
        (
            "With[{1 = 2}, 3]",
            failure("With", "lvset", "{1 = 2}, 1 = 2, 1"),
        ),
        (
            "With[{f[x] = 1}, 3]",
            failure("With", "lvset", "{f[x] = 1}, f[x] = 1, f[x]"),
        ),
        (
            "With[{x = 1, x = 2}, x]",
            failure("With", "dup", "x, {x = 1, x = 2}"),
        ),
        (
            "With[{x = 1, x := 2}, x]",
            failure("With", "dup", "x, {x = 1, x := 2}"),
        ),
        // The values are not evaluated.
        (
            "With[{x = Sin[1, 2], 1 = 2}, 3]",
            failure("With", "lvset", "{x = Sin[1, 2], 1 = 2}, 1 = 2, 1"),
        ),
        // In a nested list, after the outer values are put in.
        ("With[{x = 1}, 2, 3]", failure("With", "lvlist", "2")),
        ("With[{x = 1}, {y}, x]", failure("With", "lvws", "y$, {y$}")),
    ] {
        assert_eq!(value(&k, input), expected, "{input}");
        assert_eq!(messages(&k, input).len(), 1, "{input}");
    }
}
