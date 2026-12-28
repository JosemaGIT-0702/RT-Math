// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{failure, kernel, messages, run, value};

/// Inputs evaluated in turn in one session, each read with the contexts
/// the ones before left, and Mathematica 15's results in `InputForm`.
/// Symbols print with their full names unless in ``Global` `` or
/// ``System` ``: the printer does not follow the session's contexts yet.
#[rustfmt::skip]
const SESSION: &[(&str, &str)] = &[
    ("$Context", "\"Global`\""),
    ("$ContextPath", "{\"System`\", \"Global`\"}"),
    ("Context[]", "\"Global`\""),
    ("{Attributes[Context], Attributes[Begin], Attributes[$Context]}", "{{HoldFirst, Protected}, {Protected}, {}}"),
    // `Begin` and `End`, with a context relative to the current one.
    ("Begin[\"TCa`\"]", "\"TCa`\""),
    ("{$Context, Context[x1]}", "{\"TCa`\", \"TCa`\"}"),
    ("Begin[\"`b`\"]", "\"TCa`b`\""),
    ("End[]", "\"TCa`b`\""),
    ("End[]", "\"TCa`\""),
    ("{$Context, Context[x1]}", "{\"Global`\", \"Global`\"}"),
    ("Context[TCa`x1]", "\"TCa`\""),
    // A statement is read whole before it is evaluated.
    ("Begin[\"TCb`\"]; Context[x2]", "\"Global`\""),
    ("End[]", "\"TCb`\""),
    // A package: its public names stay on the path, its private ones not.
    ("BeginPackage[\"TCp`\"]", "\"TCp`\""),
    ("{$Context, $ContextPath}", "{\"TCp`\", {\"TCp`\", \"System`\"}}"),
    ("tcf", "TCp`tcf"),
    ("Begin[\"`Private`\"]", "\"TCp`Private`\""),
    ("tcf[x_] := x + tcg; tcg = 1", "1"),
    ("End[]", "\"TCp`Private`\""),
    ("EndPackage[]", "Null"),
    ("{$Context, $ContextPath}", "{\"Global`\", {\"TCp`\", \"System`\", \"Global`\"}}"),
    ("{tcf[1], Context[tcf], tcg, TCp`Private`tcg}", "{2, \"TCp`\", tcg, 1}"),
    // Again: the package's context once on the path.
    ("BeginPackage[\"TCp`\"]; EndPackage[]; $ContextPath", "{\"TCp`\", \"System`\", \"Global`\"}"),
    ("BeginPackage[\"`TCq`\"]", "\"Global`TCq`\""),
    ("EndPackage[]; $ContextPath", "{\"Global`TCq`\", \"TCp`\", \"System`\", \"Global`\"}"),
    // `Context` of a symbol, held, or of a name.
    ("{Context[Sin], Context[\"Sin\"], Context[Context], Context[TCc`x]}", "{\"System`\", \"System`\", \"System`\", \"TCc`\"}"),
    ("x3 = \"Sin\"; Context[x3]", "\"Global`\""),
    ("{Context[\"tcf\"], Context[\"TCp`Private`tcg\"], Context[\"`x3\"]}", "{\"TCp`\", \"TCp`Private`\", \"Global`\"}"),
    // Assigned as variables, and set back to their defaults by `=.`.
    ("$Context = \"TCd`\"", "\"TCd`\""),
    ("Context[x4]", "\"TCd`\""),
    ("$Context =.", "Null"),
    ("$ContextPath = {\"TCe`\", \"System`\", \"System`\"}", "{\"TCe`\", \"System`\", \"System`\"}"),
    ("$ContextPath =.; $ContextPath", "{\"System`\", \"Global`\"}"),
    // `Block` sets them back to their defaults, then to its values.
    ("Block[{$Context = \"TCf`\"}, {Context[], Block[{$Context}, $Context]}]", "{\"TCf`\", \"Global`\"}"),
    ("Block[{$ContextPath = {\"TCg`\"}}, $ContextPath]", "{\"TCg`\"}"),
    ("Block[{$Context = \"TCh`\"}, $ContextPath = {\"TCh`\", \"System`\"}]; {$Context, $ContextPath}", "{\"Global`\", {\"TCh`\", \"System`\"}}"),
    ("$ContextPath =.", "Null"),
];

#[test]
fn contexts_as_in_mathematica() {
    let k = kernel(&[]);
    for &(input, expected) in SESSION {
        assert_eq!(value(&k, input), expected, "{input}");
    }
    // Each statement of an input is read with the contexts the ones before
    // left.
    let values = run(&k, "Begin[\"TCi`\"]\nContext[x5]\nEnd[]").values;
    assert_eq!(values, ["\"TCi`\"", "\"TCi`\"", "\"TCi`\""]);
}

/// Mathematica's messages; where it leaves the call as it is, RT-Math
/// fails (RFC 0002, deviation 15).
#[test]
fn malformed_contexts_fail() {
    let k = kernel(&[]);
    for (input, expected) in [
        ("Begin[]", failure("Begin", "argx", "Begin, 0")),
        ("Begin[\"a`\", 2]", failure("Begin", "argx", "Begin, 2")),
        (
            "Begin[\"bad\"]",
            failure("Begin", "cxt", "Begin[\"bad\"], 1, \"`\""),
        ),
        ("Begin[1]", failure("Begin", "cxt", "Begin[1], 1, \"`\"")),
        ("End[]", failure("End", "noctx", "")),
        ("End[1]", failure("End", "argr", "End, 0")),
        ("End[1, 2]", failure("End", "argrx", "End, 2, 0")),
        (
            "BeginPackage[]",
            failure("BeginPackage", "argm", "BeginPackage, 0, 1"),
        ),
        (
            "BeginPackage[\"bad\"]",
            failure("BeginPackage", "cxt", "BeginPackage[\"bad\"], 1, \"`\""),
        ),
        // Needed packages come with `Needs`.
        (
            "BeginPackage[\"a`\", {\"b`\"}]",
            failure("BeginPackage", "argx", "BeginPackage, 2"),
        ),
        ("EndPackage[]", failure("EndPackage", "noctx", "")),
        (
            "EndPackage[1]",
            failure("EndPackage", "argr", "EndPackage, 0"),
        ),
        (
            "Context[\"tcnone\"]",
            failure("Context", "notfound", "\"tcnone\""),
        ),
        (
            "Context[\"a b\"]",
            failure("Context", "notfound", "\"a b\""),
        ),
        ("Context[1]", failure("Context", "ssle", "Context[1], 1")),
        (
            "Context[a, b]",
            failure("Context", "argt", "Context, 2, 0, 1"),
        ),
        (
            "$Context = \"bad\"",
            failure("$Context", "cxset", "$Context, \"bad\", \"`\""),
        ),
        (
            "$Context = 3",
            failure("$Context", "cxset", "$Context, 3, \"`\""),
        ),
        (
            "$ContextPath = {\"a`\", \"bad\"}",
            failure(
                "$ContextPath",
                "cxlist",
                "$ContextPath, {\"a`\", \"bad\"}, \"`\"",
            ),
        ),
        (
            "$ContextPath = \"a`\"",
            failure("$ContextPath", "cxlist", "$ContextPath, \"a`\", \"`\""),
        ),
        (
            "Block[{$Context = 3}, 1]",
            failure("$Context", "cxset", "$Context, 3, \"`\""),
        ),
    ] {
        assert_eq!(value(&k, input), expected, "{input}");
        assert_eq!(messages(&k, input).len(), 1, "{input}");
    }
    // Nothing changed.
    assert_eq!(
        value(&k, "{$Context, $ContextPath}"),
        "{\"Global`\", {\"System`\", \"Global`\"}}"
    );
    // Mathematica's text.
    assert_eq!(
        messages(&k, "$Context = \"bad\""),
        [
            "$Context::cxset: Cannot set $Context to \"bad\"; value is not a parsable context name ending in \"`\"."
        ]
    );
}
