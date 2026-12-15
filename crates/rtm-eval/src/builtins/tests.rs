// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rtm_core::{Attribute, system};

use super::*;
use crate::kernel::{Event, Input, Kernel};

/// The values of the statements of `input`, printed.
fn values(kernel: &Kernel, input: impl Into<Input>) -> Vec<String> {
    kernel
        .evaluate(input)
        .map(|event| match event {
            Event::Result(e) => kernel.input_form(&e),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn value(kernel: &Kernel, input: &str) -> String {
    let mut values = values(kernel, input);
    assert_eq!(values.len(), 1, "{input}: {values:?}");
    values.remove(0)
}

/// A failure's printed form, for `f::tag` with these parameters.
fn failure(f: &str, tag: &str, params: &str) -> String {
    format!(
        "Failure[\"{tag}\", <|\"MessageTemplate\" :> {f}::{tag}, \"MessageParameters\" -> {{{params}}}|>]"
    )
}

#[test]
fn the_table_is_consistent() {
    let mut seen = std::collections::HashSet::new();
    for builtin in TABLE.iter().flat_map(|b| b.iter()) {
        assert!(seen.insert(builtin.symbol), "registered twice: {builtin:?}");
        assert!(
            builtin.attributes.is_sorted(),
            "attributes in Mathematica's order: {builtin:?}"
        );
        for message in builtin.messages {
            assert_eq!(
                REGISTRY.message(builtin.symbol, message.tag).unwrap().text,
                message.text
            );
        }
    }
    // A message falls back to General.
    let argx = REGISTRY.message(system::Attributes, "argx").unwrap();
    assert_eq!(
        argx.text,
        "`1` called with `2` arguments; 1 argument is expected."
    );
    assert_eq!(argx.severity, Severity::Error);
    assert!(REGISTRY.message(system::Attributes, "nonesuch").is_none());
}

#[test]
fn reserved_names() {
    let kernel = Kernel::start().unwrap();
    // Not implemented: Protected, and a call fails.
    assert_eq!(value(&kernel, "Attributes[Integrate]"), "{Protected}");
    assert_eq!(
        value(&kernel, "Integrate[x, x]"),
        failure("General", "unavail", "Integrate")
    );
    // A bare name stays itself.
    assert_eq!(value(&kernel, "{Integrate, Pi}"), "{Integrate, Pi}");
    // Implemented: Mathematica's attributes.
    assert_eq!(
        value(&kernel, "Attributes[CompoundExpression]"),
        "{HoldAll, Protected, ReadProtected}"
    );
    assert_eq!(value(&kernel, "Attributes[List]"), "{Locked, Protected}");
    // Inert built-ins stay.
    assert_eq!(
        value(&kernel, "{a -> b, Hold[x], Null}"),
        "{a -> b, Hold[x], Null}"
    );
    // Other symbols have no attributes.
    assert_eq!(value(&kernel, "Attributes[f]"), "{}");
    // Every reserved name is a symbol of the session.
    for id in system::reserved_ids() {
        assert!(
            !REGISTRY.attributes()[id.index()].is_empty(),
            "{:?}",
            id.name()
        );
    }
    assert!(REGISTRY.attributes()[system::Plus.index()].contains(Attribute::Protected));
}

#[test]
fn attributes() {
    let kernel = Kernel::start().unwrap();
    // Mathematica's values and messages.
    assert_eq!(
        values(&kernel, "SetAttributes[g, {HoldAll, Flat}]; Attributes[g]"),
        ["{Flat, HoldAll}"]
    );
    assert_eq!(value(&kernel, "Attributes[\"g\"]"), "{Flat, HoldAll}");
    assert_eq!(value(&kernel, "SetAttributes[g, Orderless]"), "Null");
    assert_eq!(
        value(&kernel, "Attributes[g]"),
        "{Flat, HoldAll, Orderless}"
    );
    assert_eq!(
        value(
            &kernel,
            "ClearAttributes[g, {Flat, HoldAll}]; Attributes[g]"
        ),
        "{Orderless}"
    );
    // An attribute it does not have, or no attribute at all: ignored.
    assert_eq!(
        value(
            &kernel,
            "ClearAttributes[g, {Listable, Foo}]; Attributes[g]"
        ),
        "{Orderless}"
    );
    // Several symbols.
    assert_eq!(
        value(
            &kernel,
            "SetAttributes[{h1, \"h2\"}, Listable]; {Attributes[h1], Attributes[h2]}"
        ),
        "{{Listable}, {Listable}}"
    );
    // The attributes count at once: g holds its arguments now.
    assert_eq!(
        values(
            &kernel,
            "ClearAttributes[g, Orderless]; g[(a; b)]\nSetAttributes[g, HoldAll]\ng[(a; b)]"
        ),
        ["g[b]", "Null", "g[a; b]"]
    );
    // Protected does not stop it, as in Mathematica; Locked does.
    assert_eq!(
        value(
            &kernel,
            "SetAttributes[Integrate, Listable]; Attributes[Integrate]"
        ),
        "{Listable, Protected}"
    );
    assert_eq!(
        value(&kernel, "SetAttributes[List, Flat]"),
        failure("Attributes", "locked", "List")
    );
    assert_eq!(
        value(
            &kernel,
            "SetAttributes[k, Locked]; ClearAttributes[k, Locked]"
        ),
        failure("Attributes", "locked", "k")
    );
    // Errors change nothing.
    assert_eq!(
        value(&kernel, "SetAttributes[m, {HoldAll, Foo}]"),
        failure("Attributes", "attnf", "Foo")
    );
    assert_eq!(
        value(&kernel, "SetAttributes[{m, 1}, Flat]"),
        failure("SetAttributes", "sym", "1, 1")
    );
    assert_eq!(
        value(&kernel, "SetAttributes[m, 1]"),
        failure("SetAttributes", "sym", "1, 2")
    );
    assert_eq!(value(&kernel, "Attributes[m]"), "{}");
    assert_eq!(
        value(&kernel, "Attributes[1]"),
        failure("Attributes", "ssle", "Attributes[1], 1")
    );
    assert_eq!(
        value(&kernel, "Attributes[f[x]]"),
        failure("Attributes", "ssle", "Attributes[f[x]], 1")
    );
    assert_eq!(
        value(&kernel, "Attributes[]"),
        failure("Attributes", "argx", "Attributes, 0")
    );
    assert_eq!(
        value(&kernel, "Attributes[f, g]"),
        failure("Attributes", "argx", "Attributes, 2")
    );
    assert_eq!(
        value(&kernel, "SetAttributes[f]"),
        failure("SetAttributes", "argr", "SetAttributes, 2")
    );
    assert_eq!(
        value(&kernel, "ClearAttributes[f, g, h]"),
        failure("ClearAttributes", "argrx", "ClearAttributes, 3, 2")
    );
}

#[test]
fn sessions_are_apart() {
    let one = Kernel::start().unwrap();
    let two = Kernel::start().unwrap();
    assert_eq!(
        value(&one, "SetAttributes[p, HoldAll]; Attributes[p]"),
        "{HoldAll}"
    );
    assert_eq!(value(&two, "Attributes[p]"), "{}");
}
