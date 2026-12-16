// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checked against Mathematica 14.

use crate::testing::{failure, kernel, messages, value};

#[test]
fn own_values() {
    let k = kernel(&[]);
    assert_eq!(value(&k, "x = {1}"), "{1}");
    assert_eq!(value(&k, "x"), "{1}");
    assert_eq!(value(&k, "y := {x}; y"), "{{1}}");
    // A delayed value sees later changes; an immediate one does not.
    assert_eq!(value(&k, "z = {x}; x = 2; {y, z}"), "{{2}, {{1}}}");
    assert_eq!(value(&k, "x =.; {x, y}"), "{x, {x}}");
    // Unsetting a symbol without a value is silent.
    assert_eq!(value(&k, "x =.; x"), "x");
    assert!(messages(&k, "x =.").is_empty());
}

#[test]
fn down_values() {
    let k = kernel(&["x = 1", "f[x_] := {x}", "f[1] = one", "k[x] = 2"]);
    assert_eq!(value(&k, "{f[1], f[a], f[]}"), "{one, {a}, f[]}");
    // The arguments of the left side are evaluated: the rule is for k[1].
    assert_eq!(value(&k, "{k[1], k[x], k[y]}"), "{2, 2, k[y]}");
    // Rules apply again to their results.
    assert_eq!(
        value(
            &k,
            "len[{}] = 0; len[{_, r___}] := s[len[{r}]]; len[{a, b, c}]"
        ),
        "s[s[s[0]]]"
    );
    // The same left side replaces the rule.
    assert_eq!(value(&k, "f[y_] := {y, y}; f[a]"), "{a, a}");
    assert_eq!(value(&k, "f[1] =.; f[1]"), "{1, 1}");
    let norep = failure("Unset", "norep", "f[7], f");
    assert_eq!(value(&k, "f[7] =."), norep);
}

#[test]
fn left_sides() {
    let k = kernel(&[
        "x = 1",
        "SetAttributes[h, HoldAll]",
        "SetAttributes[o, Orderless]",
        "SetAttributes[l, Listable]",
    ]);
    // A held argument is stored as it is.
    assert_eq!(value(&k, "h[x] = 5; {h[x], h[1]}"), "{5, h[1]}");
    // An Orderless head's arguments are sorted.
    assert_eq!(value(&k, "o[b, a] = 1; o[a, b]"), "1");
    // Listable does not thread the left side, but it threads the call
    // before the rule is tried, as in Mathematica.
    assert_eq!(value(&k, "l[{1, 2}] = 3; l[{1, 2}]"), "{l[1], l[2]}");
    // Inside HoldPattern nothing is evaluated.
    assert_eq!(
        value(&k, "HoldPattern[g[x]] = 4; {g[x], g[1]}"),
        "{g[1], g[1]}"
    );
    assert_eq!(value(&k, "g[x] =.; g[1] = 6; g[x]"), "6");
}

#[test]
fn values() {
    let k = kernel(&["x = 1"]);
    // Set gives the right side, evaluated; SetDelayed gives Null.
    assert_eq!(value(&k, "y = {x}"), "{1}");
    assert_eq!(value(&k, "{y := x}"), "{Null}");
}

#[test]
fn conditions() {
    let k = kernel(&[
        "g[x_] := a /; testInt[x]",
        "g[x_] := b",
        "g[x_] := c /; testMatchQ[x, {}]",
        "g[x_] := d /; testInt[x]",
    ]);
    // As in Mathematica, a condition on the right side is one on the left:
    // d replaced a, and the rules with conditions come first.
    assert_eq!(value(&k, "{g[1], g[{}], g[s]}"), "{d, c, b}");
    // Either way of writing it is the same left side.
    assert_eq!(value(&k, "g[x_] /; testInt[x] := e; g[1]"), "e");
    assert_eq!(
        value(&k, "g[x_] := c /; testMatchQ[x, {}]; g[x_] =.; g[s]"),
        "g[s]"
    );
    // A condition may change the definitions it is tried from.
    assert_eq!(
        value(&k, "q[x_] /; (q[x] = later; True) := first; q[1]"),
        "first"
    );
    assert_eq!(value(&k, "q[1]"), "later");
}

#[test]
fn assignment_errors() {
    let k = kernel(&[]);
    assert_eq!(value(&k, "1 = 2"), failure("Set", "setraw", "1"));
    assert_eq!(
        value(&k, "\"s\" := 3"),
        failure("SetDelayed", "setraw", "\"s\"")
    );
    assert_eq!(value(&k, "1[a] = 3"), failure("Set", "setraw", "1"));
    assert_eq!(value(&k, "List = 4"), failure("Set", "wrsym", "List"));
    assert_eq!(
        value(&k, "Rule[a, b] = 5"),
        failure("Set", "write", "Rule, a -> b")
    );
    assert_eq!(value(&k, "List =."), failure("Unset", "wrsym", "List"));
    assert_eq!(
        messages(&k, "1 = 2"),
        ["Set::setraw: Cannot assign to raw object 1."]
    );
    assert_eq!(
        value(&k, "p[x_, x__] := 7"),
        failure("Pattern", "patv", "x")
    );
    assert_eq!(
        messages(&k, "p[Blank[1, 2]] := 7"),
        ["Blank::argt: Blank called with 2 arguments; 0 or 1 arguments are expected."]
    );
}

#[test]
fn limits() {
    let k = kernel(&[]);
    assert_eq!(
        value(&k, "{$RecursionLimit, $IterationLimit, $MatchStepLimit}"),
        "{1024, 4096, 100000000}"
    );
    let limset = |f: &str, v: &str, min: u32| failure(f, "limset", &format!("{f}, {v}, {min}"));
    assert_eq!(
        value(&k, "$RecursionLimit = 5"),
        limset("$RecursionLimit", "5", 20)
    );
    assert_eq!(
        value(&k, "$IterationLimit = 3"),
        limset("$IterationLimit", "3", 20)
    );
    assert_eq!(
        value(&k, "$MatchStepLimit = 0"),
        limset("$MatchStepLimit", "0", 1)
    );
    assert_eq!(
        value(&k, "$RecursionLimit = a"),
        limset("$RecursionLimit", "a", 20)
    );
    assert_eq!(
        messages(&k, "$RecursionLimit = 5"),
        [
            "$RecursionLimit::limset: Cannot set $RecursionLimit to 5; value must be Infinity or an integer at least 20."
        ]
    );
    assert_eq!(value(&k, "$RecursionLimit = 30; $RecursionLimit"), "30");
    assert_eq!(
        messages(&k, "r := {r}; r"),
        ["$RecursionLimit::reclim: Recursion depth of 30 exceeded."]
    );
    assert_eq!(value(&k, "$IterationLimit = Infinity"), "Infinity");
    assert_eq!(value(&k, "$IterationLimit"), "Infinity");
    assert_eq!(value(&k, "$RecursionLimit =.; $RecursionLimit"), "1024");
    assert_eq!(value(&k, "Clear[$IterationLimit]; $IterationLimit"), "4096");
    assert_eq!(value(&k, "$MatchStepLimit := 50; $MatchStepLimit"), "50");
    assert_eq!(
        value(&k, "$MaxResultSize = 0"),
        limset("$MaxResultSize", "0", 1)
    );
    assert_eq!(value(&k, "$MaxResultSize = 1000; $MaxResultSize"), "1000");
    assert_eq!(value(&k, "$MaxResultSize =.; $MaxResultSize"), "2147483648");
}

#[test]
fn lists() {
    let k = kernel(&[]);
    assert_eq!(value(&k, "{a, b} = {1, 2}"), "{1, 2}");
    assert_eq!(value(&k, "{a, b}"), "{1, 2}");
    assert_eq!(
        value(&k, "{a, {b, c}} = {3, {4, 5}}; {a, b, c}"),
        "{3, 4, 5}"
    );
    assert_eq!(value(&k, "{a, b} := {6, 7}"), "{Null, Null}");
    assert_eq!(value(&k, "{a, b}"), "{6, 7}");
    assert_eq!(value(&k, "{a, b} =."), "{Null, Null}");
    assert_eq!(value(&k, "{a, b}"), "{a, b}");
    assert_eq!(
        value(&k, "{a, b} = {1}"),
        failure("Set", "shape", "{a, b}, {1}")
    );
    assert_eq!(
        value(&k, "{a, b} = 9"),
        failure("Set", "shape", "{a, b}, 9")
    );
    assert_eq!(
        messages(&k, "{a, b} = 9"),
        ["Set::shape: Lists {a, b} and 9 are not the same shape."]
    );
    // The shape is checked before anything is assigned.
    assert_eq!(value(&k, "{a, {b}} = {1, 2}; a"), "a");
}

#[test]
fn sub_values() {
    let k = kernel(&["p[1][x_] := {x}", "p[y_][x_] := y"]);
    assert_eq!(value(&k, "{p[1][2], p[3][4], p[1]}"), "{{2}, 3, p[1]}");
    assert_eq!(
        value(&k, "SubValues[p]"),
        "{HoldPattern[p[1][x_]] :> {x}, HoldPattern[p[y_][x_]] :> y}"
    );
    assert_eq!(value(&k, "DownValues[p]"), "{}");
    assert_eq!(value(&k, "q[a][b][c] = 1; q[a][b][c]"), "1");
}

#[test]
fn up_values() {
    let k = kernel(&["g[f] ^= 1", "h[f[1], k] ^:= 2", "f /: m[f[x_]] := {x}"]);
    assert_eq!(
        value(&k, "{g[f], h[f[1], k], m[f[5]], g[k]}"),
        "{1, 2, {5}, g[k]}"
    );
    assert_eq!(
        value(&k, "UpValues[f]"),
        "{HoldPattern[g[f]] :> 1, HoldPattern[h[f[1], k]] :> 2, HoldPattern[m[f[x_]]] :> {x}}"
    );
    assert_eq!(value(&k, "UpValues[k]"), "{HoldPattern[h[f[1], k]] :> 2}");
    assert_eq!(value(&k, "DownValues[g]"), "{}");
    // The innermost head is the tag.
    assert_eq!(
        value(&k, "g[r[1][2]] ^= 3; UpValues[r]"),
        "{HoldPattern[g[r[1][2]]] :> 3}"
    );
    assert_eq!(value(&k, "f /: m[f[x_]] =.; m[f[5]]"), "m[f[5]]");
    assert_eq!(
        value(&k, "f /: m[f[3]] =."),
        failure("TagUnset", "norep", "m[f[3]], f")
    );
    assert_eq!(
        value(&k, "f /: g[h[f]] := 1"),
        failure("TagSetDelayed", "tagpos", "f, g[h[f]]")
    );
    assert_eq!(
        value(&k, "f /: g[1] = 1"),
        failure("TagSet", "tagnf", "f, g[1]")
    );
    assert_eq!(
        messages(&k, "f /: g[1] = 1"),
        ["TagSet::tagnf: Tag f not found in g[1]."]
    );
    // An atom's tag is its head.
    assert_eq!(
        value(&k, "g[1] ^= 2"),
        failure("UpSet", "write", "Integer, g[1]")
    );
    // With TagSet, only the tag must not be protected.
    assert_eq!(value(&k, "Protect[n]; f /: n[f] = 5; n[f]"), "5");
    assert_eq!(
        value(&k, "Protect[f]; f /: n[f] = 2"),
        failure("TagSet", "write", "f, n[f]")
    );
    assert_eq!(
        value(&k, "g[1, f] ^:= 4"),
        failure("UpSetDelayed", "write", "Integer, g[1, f]")
    );
}

#[test]
fn rule_order() {
    let k = kernel(&[
        "SetAttributes[hc, HoldAllComplete]",
        "g[x_] := down",
        "f /: g[f] := up",
        "k /: g[h, k] := upk",
        "h /: g[h, k] := uph",
        "f /: hc[f] := up",
    ]);
    // Up-values come before down-values, from the first argument.
    assert_eq!(value(&k, "{g[f], g[h, k], g[a]}"), "{up, uph, down}");
    // HoldAllComplete heads use no up-values.
    assert_eq!(value(&k, "hc[f]"), "hc[f]");
    // Down-values on a built-in, once unprotected.
    assert_eq!(
        value(&k, "Unprotect[Rule]; Rule[a, b] = 5; Rule[a, b]"),
        "5"
    );
}
