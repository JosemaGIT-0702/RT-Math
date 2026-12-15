// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checked against Mathematica 14.

use crate::kernel::Kernel;
use crate::testing::{failure, run};

/// The value of `input`, a single statement.
fn value(kernel: &Kernel, input: &str) -> String {
    let mut values = run(kernel, input).values;
    assert_eq!(values.len(), 1, "{input}: {values:?}");
    values.remove(0)
}

/// The messages of `input`.
fn messages(kernel: &Kernel, input: &str) -> Vec<String> {
    run(kernel, input).messages
}

fn kernel(setup: &[&str]) -> Kernel {
    let kernel = Kernel::start().unwrap();
    for input in setup {
        let run = run(&kernel, *input);
        assert!(run.messages.is_empty(), "{input}: {:?}", run.messages);
    }
    kernel
}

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
    // Assignments step 6c brings.
    assert_eq!(
        value(&k, "{a, b} = {1, 2}"),
        failure("General", "unavail", "{a, b}")
    );
    assert_eq!(
        value(&k, "f[a][b] = 1"),
        failure("General", "unavail", "f[a][b]")
    );
}

#[test]
fn clear() {
    let k = kernel(&[
        "SetAttributes[{t1, t2, t3}, Listable]",
        "t1 = 1",
        "t2[x_] := 2",
        "t3 = 3",
        "tu = 4",
    ]);
    assert_eq!(
        value(&k, "Clear[t1, \"t2\"]; {t1, t2[a], Attributes[t1]}"),
        "{t1, t2[a], {Listable}}"
    );
    assert_eq!(value(&k, "ClearAll[t3]; {t3, Attributes[t3]}"), "{t3, {}}");
    // Name patterns.
    assert_eq!(value(&k, "Clear[\"t*\"]; tu"), "tu");
    assert_eq!(value(&k, "Clear[1]"), failure("Clear", "ssym", "1"));
    assert_eq!(value(&k, "Clear[List]"), failure("Clear", "wrsym", "List"));
    assert_eq!(
        value(&k, "SetAttributes[t4, Locked]; ClearAll[t4]"),
        failure("ClearAll", "locked", "t4")
    );
    // Nothing changes when an argument fails.
    assert_eq!(value(&k, "t5 = 5; Clear[t5, 1]; t5"), "5");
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
}
