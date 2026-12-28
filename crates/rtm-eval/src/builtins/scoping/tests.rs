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

/// Input and Mathematica 15's result in `InputForm`, with numbers of
/// its own for each row: the symbol table is shared by every test, so a
/// number used before would be skipped.
#[rustfmt::skip]
const MODULES: &[(&str, &str)] = &[
    // New symbols, one number for each `Module`, even without variables.
    ("$ModuleNumber = 1000; Module[{x, y}, {x, y}]", "{x$1000, y$1000}"),
    ("$ModuleNumber = 1100; Module[{}, $ModuleNumber]", "1101"),
    ("$ModuleNumber = 1200; Module[{x}, x]; $ModuleNumber", "1201"),
    ("$ModuleNumber = 1300; Module[{x}, Module[{y}, {x, y}]]", "{x$1300, y$1301}"),
    ("$ModuleNumber = 1400; Module[{x$}, x$]", "x$1400"),
    ("$ModuleNumber = 1500; Module[{a`x}, a`x]", "a`x$1500"),
    ("$ModuleNumber = 1600; Module[{x}, Hold[x]]", "Hold[x$1600]"),
    ("$ModuleNumber = 1700; {Module[{x}, x], Module[{x}, x]}", "{x$1700, x$1701}"),
    ("Attributes[Evaluate[Module[{x}, x]]]", "{Temporary}"),
    // A number whose names exist is skipped.
    ("$ModuleNumber = 3000; w$3000; Module[{w}, {w, $ModuleNumber}]", "{w$3001, 3002}"),
    // Values: evaluated before the symbols are made, outside.
    ("Module[{x = 1 + 1}, x]", "2"),
    ("$ModuleNumber = 1800; Module[{x = 1 + 1}, Hold[x]]", "Hold[x$1800]"),
    ("$ModuleNumber = 1900; Module[{z = $ModuleNumber}, {z, $ModuleNumber}]", "{1900, 1901}"),
    ("$ModuleNumber = 2000; Module[{x = Module[{y}, y]}, {x, $ModuleNumber}]", "{y$2000, 2002}"),
    ("Module[{x = y, y = 2}, {x, y}]", "{y, 2}"),
    ("Module[{x = 1}, Module[{x = x + 1}, x]]", "2"),
    ("$ModuleNumber = 2100; Module[{x = 1}, OwnValues[x]]", "{HoldPattern[x$2100] :> 1}"),
    ("$ModuleNumber = 2200; Module[{x := 1 + 1}, OwnValues[x]]", "{HoldPattern[x$2200] :> 1 + 1}"),
    ("Module[{x := 1}, x]", "1"),
    ("Module[{x = Sequence[1, 2]}, f[x]]", "f[1, 2]"),
    ("Module[{x}, x = 3; x]", "3"),
    ("Module[{}, 5]", "5"),
    // Scoping constructs inside.
    ("Module[{x}, Function[x, x]]", "Function[x, x]"),
    ("$ModuleNumber = 2300; Module[{x}, Function[y, x + y]]", "Function[y$, x$2300 + y$]"),
    ("Module[{x}, x_ -> x]", "x_ -> x"),
    ("Module[{x}, With[{x = 2}, x]]", "2"),
    ("Attributes[Module]", "{HoldAll, Protected}"),
    // `$ModuleNumber`.
    ("$ModuleNumber = 5; $ModuleNumber", "5"),
    ("$ModuleNumber = 9; $ModuleNumber =.; $ModuleNumber", "1"),
];

#[test]
fn module_makes_symbols_as_in_mathematica() {
    let k = kernel(&[]);
    let wrong: Vec<String> = MODULES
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

/// Mathematica's messages; where it leaves the `Module` as it is, RT-Math
/// fails (RFC 0002, deviation 15).
#[test]
fn malformed_modules_fail() {
    let k = kernel(&[]);
    for (input, expected) in [
        ("Module[]", failure("Module", "argm", "Module, 0, 2")),
        ("Module[{x}]", failure("Module", "argmu", "Module, 2")),
        (
            "Module[{x}, 1, 2]",
            failure("Module", "argrx", "Module, 3, 2"),
        ),
        ("Module[x, x]", failure("Module", "lvlist", "x")),
        ("Module[{1}, 2]", failure("Module", "lvsym", "{1}, 1")),
        ("Module[{x, x}, 1]", failure("Module", "dup", "x, {x, x}")),
        (
            "Module[{x = 1, x}, 1]",
            failure("Module", "dup", "x, {x = 1, x}"),
        ),
        (
            "Module[{1 = 2}, 3]",
            failure("Module", "lvset", "{1 = 2}, 1 = 2, 1"),
        ),
        (
            "Module[{f[x] = 1}, 1]",
            failure("Module", "lvset", "{f[x] = 1}, f[x] = 1, f[x]"),
        ),
        // The values are not evaluated.
        (
            "Module[{x = Sin[1, 2], 1 = 2}, 3]",
            failure("Module", "lvset", "{x = Sin[1, 2], 1 = 2}, 1 = 2, 1"),
        ),
        (
            "$ModuleNumber = 0",
            failure("$ModuleNumber", "set", "$ModuleNumber, 0"),
        ),
        (
            "$ModuleNumber = 1.5",
            failure("$ModuleNumber", "set", "$ModuleNumber, 1.5"),
        ),
        (
            "$ModuleNumber = Infinity",
            failure("$ModuleNumber", "set", "$ModuleNumber, Infinity"),
        ),
    ] {
        assert_eq!(value(&k, input), expected, "{input}");
        assert_eq!(messages(&k, input).len(), 1, "{input}");
    }
    // A value that cannot be set leaves the number as it was.
    assert_eq!(
        value(&k, "$ModuleNumber = 7; $ModuleNumber = 0; $ModuleNumber"),
        "7"
    );
}

/// Whether `Global`name` still exists, once the statements sent before are
/// done, their collection included.
fn exists(k: &crate::Kernel, name: &str) -> bool {
    value(k, "Null");
    rtm_core::SymbolId::lookup(&format!("Global`{name}")).is_some()
}

/// Temporary symbols nothing refers to are freed after each statement, as
/// in Mathematica; those something outside refers to stay, with their
/// values. Unlike Mathematica, cycles are freed too.
#[test]
fn temporaries_are_collected() {
    let k = kernel(&[]);
    // A value copied out, a definition of itself, a chain: freed.
    assert_eq!(
        value(&k, "$ModuleNumber = 5000; Module[{c}, c = 5; c]"),
        "5"
    );
    assert!(!exists(&k, "c$5000"));
    assert_eq!(
        value(&k, "$ModuleNumber = 5100; Module[{n}, n[j_] := j; n[2]]"),
        "2"
    );
    assert!(!exists(&k, "n$5100"));
    assert_eq!(
        value(&k, "$ModuleNumber = 5200; Module[{p, q}, p = 1; q := p; q]"),
        "1"
    );
    assert!(!exists(&k, "p$5200") && !exists(&k, "q$5200"));
    assert_eq!(value(&k, "$ModuleNumber = 5300; Module[{x}, x]; 0"), "0");
    assert!(!exists(&k, "x$5300"));
    // A cycle: freed.
    value(
        &k,
        "$ModuleNumber = 5400; Module[{a, b}, a[] := b; b[] := a; 0]",
    );
    assert!(!exists(&k, "a$5400") && !exists(&k, "b$5400"));
    // Referred to by an ordinary symbol's definition: kept, with its value,
    // until that goes.
    value(&k, "$ModuleNumber = 5500; Module[{e}, e = 1; g = Hold[e]]");
    assert!(exists(&k, "e$5500"));
    assert_eq!(value(&k, "g /. Hold[v_] :> v"), "1");
    value(&k, "Clear[g]");
    assert!(!exists(&k, "e$5500"));
    value(&k, "$ModuleNumber = 5600; Module[{m}, m = 2; h := m]");
    assert_eq!(value(&k, "h"), "2");
    // Through another temporary symbol's definition, sharing its nodes.
    value(
        &k,
        "$ModuleNumber = 5700; Module[{a, b}, b = 5; a = Hold[b]; u = a]",
    );
    assert_eq!(value(&k, "u /. Hold[v_] :> v"), "5");
    assert!(exists(&k, "b$5700") && !exists(&k, "a$5700"));
    value(&k, "Clear[u]");
    assert!(!exists(&k, "b$5700"));
}

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const BLOCKS: &[(&str, &str)] = &[
    // The body's value is evaluated again once the variables are back.
    ("bx = 5; Block[{bx}, bx]", "5"),
    ("bx = 5; Block[{bx}, Hold[bx]]", "Hold[bx]"),
    ("bx = 5; Block[{bx}, Hold[Evaluate[bx]]]", "Hold[bx]"),
    ("bx = 5; Block[{bx}, Unevaluated[bx]]", "5"),
    ("bf[1] = 2; Block[{bf}, {bf[1]}]", "{2}"),
    ("bf[1] = 2; Block[{bf}, {bf[1], Attributes[bf]}]", "{2, {}}"),
    // Values: given with `=`, evaluated first, all with the outer
    // variables in view; with `:=`, as they are.
    ("bx = 5; Block[{bx = bx + 1}, bx]", "6"),
    ("bx = 5; Block[{bx = 2, by = bx}, by]", "5"),
    ("bx = 5; {Block[{bx = 1}, bx = 2; bx], bx}", "{2, 5}"),
    ("bx = 5; Block[{bx = 1}, Hold[Evaluate[OwnValues[bx]]]]", "Hold[{HoldPattern[bx] :> 1}]"),
    ("bx = 5; Block[{bx := 1 + 1}, Hold[Evaluate[OwnValues[bx]]]]", "Hold[{HoldPattern[bx] :> 1 + 1}]"),
    ("bx = 5; Block[{bx}, Hold[Evaluate[OwnValues[bx]]]]", "Hold[{}]"),
    ("bx = 5; Block[{bx}, bx = 7; Block[{bx = 8}, bx]]", "8"),
    // Every definition and attribute goes, and comes back.
    ("bf[1] = 2; SetAttributes[bf, Listable]; Block[{bf}, Hold[Evaluate[{bf[1], Attributes[bf]}]]]", "Hold[{bf[1], {}}]"),
    ("bf[1] = 2; SetAttributes[bf, Listable]; Block[{bf}, bf[1] = 3]; {bf[1], Attributes[bf]}", "{2, {Listable}}"),
    ("bg /: bh[bg] = 3; Block[{bg}, Hold[Evaluate[bh[bg]]]]", "Hold[bh[bg]]"),
    ("bf::m = \"hi\"; Block[{bf}, Hold[Evaluate[Messages[bf]]]]", "Hold[{}]"),
    ("bf::m = \"hi\"; Messages[bf]", "{HoldPattern[bf::m] :> \"hi\"}"),
    ("Block[{Sin}, Hold[Evaluate[{Attributes[Sin], Sin[1] = 3; Sin[1]}]]]", "Hold[{{}, 3}]"),
    ("Sin[1]", "Sin[1]"),
    ("Attributes[Sin]", "{Listable, NumericFunction, Protected}"),
    // Settings: set back to their default, then to the value.
    ("Block[{$RecursionLimit = 50}, Block[{$RecursionLimit}, Hold[Evaluate[$RecursionLimit]]]]", "Hold[1024]"),
    ("Block[{$IterationLimit = 50}, Block[{$IterationLimit}, Hold[Evaluate[$IterationLimit]]]]", "Hold[4096]"),
    ("Block[{$RecursionLimit = 50}, $RecursionLimit = 60; $RecursionLimit]", "60"),
    ("{Block[{$RecursionLimit = 50}, 0], $RecursionLimit}", "{0, 1024}"),
    ("$ModuleNumber = 6000; Block[{$ModuleNumber}, Hold[Evaluate[$ModuleNumber]]]", "Hold[1]"),
    ("$ModuleNumber = 6001; Block[{$ModuleNumber = 6100}, Module[{z}, Hold[z]]]", "Hold[z$6100]"),
    ("$ModuleNumber = 6002; Block[{$ModuleNumber = 6200}, 0]; $ModuleNumber", "6002"),
    // Not a scoping construct: nothing is renamed.
    ("With[{bx = 1}, Hold[Block[{bx}, bx]]]", "Hold[Block[{1}, 1]]"),
    ("$ModuleNumber = 6300; Module[{bx}, Hold[Block[{bx}, bx]]]", "Hold[Block[{bx$6300}, bx$6300]]"),
    ("Block[{}, 1 + 1]", "2"),
];

#[test]
fn block_localizes_as_in_mathematica() {
    let k = kernel(&[]);
    let wrong: Vec<String> = BLOCKS
        .iter()
        .filter_map(|&(input, expected)| {
            let got = value(&k, &format!("ClearAll[bx, by, bf, bg, bh]; {input}"));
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

/// Mathematica's messages; where it leaves the `Block` as it is, or goes
/// on with a setting's default, RT-Math fails (RFC 0002, deviation 15).
#[test]
fn malformed_blocks_fail() {
    let k = kernel(&[]);
    value(&k, "lk = 3; SetAttributes[lk, Locked]");
    for (input, expected) in [
        ("Block[]", failure("Block", "argrx", "Block, 0, 2")),
        ("Block[{x}]", failure("Block", "argr", "Block, 2")),
        ("Block[{x}, 1, 2]", failure("Block", "argrx", "Block, 3, 2")),
        ("Block[x, 1]", failure("Block", "lvlist", "x")),
        ("Block[{1}, 2]", failure("Block", "lvsym", "{1}, 1")),
        ("Block[{x, x}, 1]", failure("Block", "dup", "x, {x, x}")),
        (
            "Block[{1 = 2}, 1]",
            failure("Block", "lvset", "{1 = 2}, 1 = 2, 1"),
        ),
        ("Block[{lk}, 1]", failure("Block", "lockv", "lk, {lk}")),
        (
            "Block[{lk = 4}, 1]",
            failure("Block", "lockt", "lk, lk = 4, {lk = 4}"),
        ),
        // Before the values are evaluated.
        (
            "Block[{x = Sin[1, 2], lk}, 1]",
            failure("Block", "lockv", "lk, {x = Sin[1, 2], lk}"),
        ),
        (
            "Block[{$RecursionLimit = -1}, 1]",
            failure("$RecursionLimit", "limset", "$RecursionLimit, -1, 20"),
        ),
    ] {
        assert_eq!(value(&k, input), expected, "{input}");
        assert_eq!(messages(&k, input).len(), 1, "{input}");
    }
    // A failure or a limit reached inside gives everything back.
    assert_eq!(
        value(
            &k,
            "{Block[{$RecursionLimit = 50, lk2 = 1}, 1]; $RecursionLimit, lk2}"
        ),
        "{1024, lk2}"
    );
    assert_eq!(
        value(
            &k,
            "Block[{$RecursionLimit = 30, rx = 1}, rg[n_] := 1 + rg[n - 1]; rg[100]]"
        ),
        failure("$RecursionLimit", "reclim", "30")
    );
    assert_eq!(value(&k, "{$RecursionLimit, rx}"), "{1024, rx}");
}
