// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checked against Mathematica 14.

use crate::testing::{failure, kernel, messages, value};

#[test]
fn replace_all() {
    let k = kernel(&[]);
    let cases = [
        ("f[a] /. f -> g", "g[a]"),
        ("f[a, b] /. {a -> 1, b -> 2}", "f[1, 2]"),
        ("f[a] /. {{a -> 1}, {a -> 2}}", "{f[1], f[2]}"),
        // The whole first; the parts of a replaced part stay.
        ("f[g[a]] /. {g[x_] -> h[x], f[x_] -> k[x]}", "k[g[a]]"),
        ("f[a, a] /. a -> b", "f[b, b]"),
        ("f[a] /. {}", "f[a]"),
        ("{a, b} /. <|a -> 1|>", "{1, b}"),
        // The values of an association are parts; its keys are not.
        ("<|a -> b, b -> a|> /. {a -> 1}", "<|a -> b, b -> 1|>"),
        // The right side goes in unevaluated.
        ("Hold[f[a]] /. f[x_] :> g[x + 1]", "Hold[g[a + 1]]"),
        ("Hold[a + a] /. a -> b", "Hold[b + b]"),
        // A condition on the right side of :> is a condition.
        ("{f[1], f[a]} /. f[x_] :> yes /; testInt[x]", "{yes, f[a]}"),
        ("f[a] /. f[x_] -> 1 /; testInt[x]", "1 /; testInt[a]"),
        // The one-argument operator form stays.
        ("ReplaceAll[f[a]]", "ReplaceAll[f[a]]"),
    ];
    for (input, expected) in cases {
        assert_eq!(value(&k, input), expected, "{input}");
    }
}

#[test]
fn replace() {
    let k = kernel(&[]);
    let cases = [
        ("Replace[f[g[a]], g[x_] -> h[x]]", "f[g[a]]"),
        ("Replace[f[g[a]], g[x_] -> h[x], 1]", "f[h[a]]"),
        // The deepest first, each part with its own parts replaced.
        (
            "Replace[f[g[a]], {g[x_] -> h[x], f[x_] -> k[x]}, {0, Infinity}]",
            "k[h[a]]",
        ),
        ("Replace[f[g[a], a], a -> b, {1}]", "f[g[a], b]"),
        ("Replace[f[a, b], {a -> 1, b -> 2}, {1}]", "f[1, 2]"),
        ("Replace[f[g[a]], a -> b, -1]", "f[g[b]]"),
        ("Replace[f[g[a], b], p_ :> {p}, -1]", "f[{g[{a}]}, {b}]"),
        ("Replace[f[g[a], b], p_ :> {p}, -2]", "f[{g[a]}, b]"),
        (
            "Replace[f[g[a], b], p_ :> {p}, {-2, -1}]",
            "f[{g[{a}]}, {b}]",
        ),
        ("Replace[{{a}}, {a} -> 1, Infinity]", "{1}"),
        ("Replace[f[a], {{a -> 1}, {f[_] -> 2}}]", "{f[a], 2}"),
        ("Replace[f[a][b], f -> g, All]", "f[a][b]"),
        ("Replace[f[a][b], f -> g, All, Heads -> True]", "g[a][b]"),
        ("Replace[<|a -> b|>, b -> c, {1}]", "<|a -> c|>"),
    ];
    for (input, expected) in cases {
        assert_eq!(value(&k, input), expected, "{input}");
    }
}

#[test]
fn replace_repeated() {
    let k = kernel(&["d[x_] := c[2]"]);
    assert_eq!(value(&k, "f[f[f[a]]] //. f[x_] :> x"), "a");
    // Each result is evaluated before the next round: d[1] becomes c[2].
    assert_eq!(value(&k, "c[1] //. {c[1] :> d[1], c[2] -> e}"), "e");
    assert_eq!(
        value(&k, "ReplaceRepeated[a, {{a -> b}, {a -> c}}]"),
        "{b, c}"
    );
    // At the limit, the last result, with a warning.
    let input = "ReplaceRepeated[x, x -> g[x], MaxIterations -> 5]";
    assert_eq!(value(&k, input), "g[g[g[g[g[x]]]]]");
    assert_eq!(
        messages(&k, input),
        ["ReplaceRepeated::rrlim: Exiting after x scanned 5 times."]
    );
    // The warning is logged as a Warning; the value stays.
    assert_eq!(
        value(&k, &format!("{{{input}, $MessageFailures}}")),
        "{g[g[g[g[g[x]]]]], {Warning[\"rrlim\", <|\"MessageTemplate\" :> \
         ReplaceRepeated::rrlim, \"MessageParameters\" -> {x, 5}|>]}}"
    );
}

#[test]
fn replace_list() {
    let k = kernel(&[]);
    let cases = [
        (
            "ReplaceList[f[a, b, c], f[x___, y__] :> {{x}, {y}}]",
            "{{{}, {a, b, c}}, {{a}, {b, c}}, {{a, b}, {c}}}",
        ),
        (
            "ReplaceList[f[a, b, c], f[x___, y__] :> {{x}, {y}}, 2]",
            "{{{}, {a, b, c}}, {{a}, {b, c}}}",
        ),
        ("ReplaceList[a, {a -> 1, a -> 2, x_ -> 3}]", "{1, 2, 3}"),
        ("ReplaceList[a, {{a -> 1}, {a -> 2}}]", "{{1}, {2}}"),
        ("ReplaceList[a, b -> 1]", "{}"),
    ];
    for (input, expected) in cases {
        assert_eq!(value(&k, input), expected, "{input}");
    }
}

#[test]
fn errors() {
    let k = kernel(&[]);
    let cases = [
        ("f[a] /. 1", failure("ReplaceAll", "reps", "{1}")),
        (
            "f[a] /. {a -> 1, 2}",
            failure("ReplaceAll", "reps", "{a -> 1, 2}"),
        ),
        (
            "f[a] /. {{a -> 1}, 2}",
            failure("ReplaceAll", "rmix", "{{a -> 1}, 2}"),
        ),
        (
            "ReplaceAll[1, 2, 3]",
            failure("ReplaceAll", "argt", "ReplaceAll, 3, 1, 2"),
        ),
        ("Replace[f[a], 1]", failure("Replace", "reps", "{1}")),
        ("ReplaceList[a, 1]", failure("ReplaceList", "reps", "{1}")),
        ("a /. f[x_, x__] -> 1", failure("Pattern", "patv", "x")),
        ("Replace[f[a], a -> b, x]", failure("Replace", "level", "x")),
        (
            "Replace[a, a -> b, {0}, Foo -> 1]",
            failure("Replace", "optx", "Foo, Replace[a, a -> b, {0}, Foo -> 1]"),
        ),
        (
            "Replace[a, a -> b, {0}, 5]",
            failure("Replace", "nonopt", "5, 3, Replace[a, a -> b, {0}, 5]"),
        ),
        (
            "Replace[f[a], a -> b, {1}, Heads -> 1]",
            failure("Replace", "opttf", "Heads, 1"),
        ),
        (
            "ReplaceRepeated[x, x -> g[x], MaxIterations -> -1]",
            failure("ReplaceRepeated", "iopnf", "MaxIterations, -1"),
        ),
        (
            "ReplaceList[f[a], f[_] -> 1, -1]",
            failure("ReplaceList", "innf", "ReplaceList[f[a], f[_] -> 1, -1], 3"),
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(value(&k, input), expected, "{input}");
    }
    assert_eq!(
        messages(&k, "f[a] /. {{a -> 1}, 2}"),
        ["ReplaceAll::rmix: Elements of {{a -> 1}, 2} are a mixture of lists and nonlists."]
    );
    assert_eq!(
        messages(&k, "Replace[a, a -> b, {0}, 5]"),
        [
            "Replace::nonopt: Options expected (instead of 5) beyond position 3 in Replace[a, a -> b, {0}, 5]. An option must be a rule or a list of rules."
        ]
    );
}
