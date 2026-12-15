// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checked against Mathematica 14.

use crate::testing::{failure, kernel, messages, value};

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
fn clear_keeps_defaults_and_messages() {
    let k = kernel(&["t1::m = \"M\"", "Default[t1] = 0", "t1[x_] := 1"]);
    assert_eq!(
        value(
            &k,
            "Clear[t1]; {DownValues[t1], Messages[t1], DefaultValues[t1]}"
        ),
        "{{}, {HoldPattern[t1::m] :> \"M\"}, {HoldPattern[Default[t1]] :> 0}}"
    );
    assert_eq!(
        value(&k, "ClearAll[t1]; {Messages[t1], DefaultValues[t1]}"),
        "{{}, {}}"
    );
}

#[test]
fn protection() {
    let k = kernel(&[]);
    assert_eq!(value(&k, "Protect[fa, ga]"), "{\"fa\", \"ga\"}");
    assert_eq!(value(&k, "Protect[fa]"), "{}");
    assert_eq!(value(&k, "Attributes[fa]"), "{Protected}");
    assert_eq!(value(&k, "fa = 1"), failure("Set", "wrsym", "fa"));
    assert_eq!(value(&k, "Unprotect[fa, ga, ha]"), "{\"fa\", \"ga\"}");
    assert_eq!(value(&k, "fa = 1"), "1");
    assert_eq!(value(&k, "Protect[{ae, \"be\"}]"), "{\"ae\", \"be\"}");
    assert_eq!(value(&k, "Unprotect[Plus]"), "{\"Plus\"}");
    assert_eq!(value(&k, "Protect[Plus]"), "{\"Plus\"}");
    assert_eq!(
        value(&k, "Unprotect[Foo`bar]; Protect[Foo`bar]"),
        "{\"Foo`bar\"}"
    );
    assert_eq!(value(&k, "Protect[\"zqp*\"]"), "{}");
    assert_eq!(
        value(&k, "{zqp1, zqp2}; Protect[\"zqp*\"]"),
        "{\"zqp1\", \"zqp2\"}"
    );
    assert_eq!(value(&k, "Protect[1]"), failure("Protect", "pssl", "1"));
    assert_eq!(
        messages(&k, "Protect[1]"),
        ["Protect::pssl: 1 is not a string, symbol or list of strings and symbols."]
    );
    assert_eq!(
        value(&k, "SetAttributes[lk, Locked]; Protect[lk]"),
        failure("Protect", "locked", "lk")
    );
    assert_eq!(value(&k, "Attributes[lk]"), "{Locked}");
}
