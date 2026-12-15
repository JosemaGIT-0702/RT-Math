// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checked against Mathematica 14.

use crate::testing::{failure, kernel, messages, value};

#[test]
fn as_written() {
    let k = kernel(&[
        "qb[x_] /; x > 0 := 1",
        "qc[x_] := 2 /; x > 0",
        "HoldPattern[qc[1]] = 3",
        "ad = 6",
        "f[2] = 3",
        "f[y_] := y",
    ]);
    assert_eq!(
        value(&k, "DownValues[qb]"),
        "{HoldPattern[qb[x_] /; x > 0] :> 1}"
    );
    assert_eq!(
        value(&k, "DownValues[qc]"),
        "{HoldPattern[HoldPattern[qc[1]]] :> 3, HoldPattern[qc[x_]] :> 2 /; x > 0}"
    );
    assert_eq!(value(&k, "OwnValues[ad]"), "{HoldPattern[ad] :> 6}");
    assert_eq!(
        value(&k, "DownValues[\"f\"]"),
        "{HoldPattern[f[2]] :> 3, HoldPattern[f[y_]] :> y}"
    );
    assert_eq!(value(&k, "DownValues[undefined]"), "{}");
    assert_eq!(
        value(&k, "DownValues[1]"),
        failure("DownValues", "sym", "1, 1")
    );
}

#[test]
fn assigned() {
    let k = kernel(&[]);
    let rules = "{HoldPattern[fv[x_]] :> 1, HoldPattern[fv[1]] :> 2, fv[x_, y_] -> 3, \
                 HoldPattern[fv[x_, x_]] :> 4}";
    assert_eq!(
        value(&k, &format!("DownValues[fv] = {rules}; DownValues[fv]")),
        // The order given, the rule without patterns first.
        "{HoldPattern[fv[1]] :> 2, HoldPattern[fv[x_]] :> 1, HoldPattern[fv[x_, y_]] :> 3, HoldPattern[fv[x_, x_]] :> 4}"
    );
    assert_eq!(value(&k, "{fv[1], fv[2, 2]}"), "{2, 3}");
    assert_eq!(
        value(&k, "DownValues[fv] = 5"),
        failure("DownValues", "vlist", "DownValues[fv], 5")
    );
    assert_eq!(value(&k, "DownValues[fv] = {}; fv[1]"), "fv[1]");
    assert_eq!(
        value(&k, "Protect[fv]; DownValues[fv] = {}"),
        failure("Set", "write", "fv, DownValues[fv]")
    );
}

#[test]
fn message_texts() {
    let k = kernel(&["fd::tag = \"Text `1`.\""]);
    assert_eq!(value(&k, "fd::tag"), "\"Text `1`.\"");
    assert_eq!(
        value(&k, "Messages[fd]"),
        "{HoldPattern[fd::tag] :> \"Text `1`.\"}"
    );
    assert_eq!(messages(&k, "Message[fd::tag, 5]"), ["fd::tag: Text 5."]);
    // Messages can be set on protected symbols.
    assert_eq!(value(&k, "Protect[fd]; fd::two = \"Two\""), "\"Two\"");
    assert_eq!(value(&k, "Plus::xx = \"X\"; Plus::xx"), "\"X\"");
    // General's are the fallback for messages, not for MessageName.
    assert_eq!(
        value(&k, "General::mytag = \"Gen\"; gd::mytag"),
        "gd::mytag"
    );
    assert_eq!(messages(&k, "Message[gd::mytag]"), ["gd::mytag: Gen"]);
    // A program's text replaces the registered one.
    assert_eq!(
        messages(&k, "Unprotect[Plus]; Clear::ssym = \"Not `1`.\"; Clear[1]"),
        ["Clear::ssym: Not 1."]
    );
    assert_eq!(
        value(&k, "fd::tag =.; Messages[fd]"),
        "{HoldPattern[fd::two] :> \"Two\"}"
    );
    assert_eq!(
        value(&k, "fd::tag =."),
        failure("Unset", "norep", "fd::tag, fd")
    );
}

#[test]
fn defaults() {
    let k = kernel(&[
        "Default[dd] = 0",
        "dd[x_.] := {x}",
        "Default[dh] = a",
        "Default[dh, 2] = b",
        "dh[x_., y_.] := {x, y}",
        "Default[di, 2] = b",
        "di[x_., y_.] := {x, y}",
    ]);
    assert_eq!(value(&k, "{dd[], dd[5]}"), "{{0}, {5}}");
    assert_eq!(
        value(&k, "DefaultValues[dd]"),
        "{HoldPattern[Default[dd]] :> 0}"
    );
    // Default[f] comes first, as in Mathematica.
    assert_eq!(value(&k, "{dh[], dh[t]}"), "{{a, a}, {t, a}}");
    assert_eq!(value(&k, "di[t]"), "{t, b}");
    assert_eq!(
        value(
            &k,
            "{Default[Plus], Default[Times], Default[Power, 2], Default[Power]}"
        ),
        "{0, 1, 1, Default[Power]}"
    );
    assert_eq!(
        value(&k, "Default[Plus] = 3"),
        failure("Set", "write", "Plus, Default[Plus]")
    );
    assert_eq!(value(&k, "Default[dd] =.; dd[]"), "dd[]");
}
