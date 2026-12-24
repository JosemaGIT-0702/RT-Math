// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rtm_lang::{Contexts, parse};

use super::*;

fn expr(src: &str) -> Expr {
    parse(src, &Contexts::default()).unwrap()
}

fn pattern(src: &str) -> Pattern {
    Pattern::new(&expr(src)).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn error(src: &str) -> PatternError {
    Pattern::new(&expr(src)).expect_err(src)
}

fn name(short: &str) -> SymbolId {
    SymbolId::intern(&format!("Global`{short}")).unwrap()
}

#[test]
fn names_get_one_slot_each_in_order() {
    let p = pattern("f[x_, g[y__, x_], z_. , y__]");
    assert_eq!(p.names(), [name("x"), name("y"), name("z")]);
    // Heads come before arguments.
    assert_eq!(pattern("h_[a_]").names(), [name("h"), name("a")]);
    // Names in an exception still get a slot.
    assert_eq!(pattern("Except[x_, y_]").names(), [name("x"), name("y")]);
    assert_eq!(pattern("f[1, _]").names(), []);
}

#[test]
fn literal_patterns() {
    for src in [
        "f[x, 1]",
        "x",
        "\"s_\"",
        "Verbatim[x_]",
        "HoldPattern[1 + 1]",
        "Verbatim[f][x]",
    ] {
        let p = pattern(src);
        assert_eq!(p.is_literal(), !src.starts_with("Verbatim[f]"), "{src}");
    }
    // Verbatim[x_] matches the expression x_ itself.
    let Node::Literal(e) = &pattern("Verbatim[x_]").root else {
        panic!()
    };
    assert_eq!(*e, expr("x_"));
    // HoldPattern is analyzed as what it holds.
    assert!(!pattern("HoldPattern[x_]").is_literal());
    assert_eq!(pattern("HoldPattern[x_]").names(), [name("x")]);
}

#[test]
fn lengths() {
    let len = |src: &str| {
        let l = pattern(src).root.len();
        (l.min, (l.max != usize::MAX).then_some(l.max))
    };
    let cases: &[(&str, (usize, Option<usize>))] = &[
        ("_", (1, Some(1))),
        ("x__", (1, None)),
        ("___h", (0, None)),
        // A default counts only where an element can be missing.
        ("x_:0", (1, Some(1))),
        ("PatternSequence[x_:0, _]", (1, Some(2))),
        ("Alternatives[x_:0, __]", (1, None)),
        ("a | __", (1, None)),
        ("a | ___", (0, None)),
        ("a..", (1, None)),
        ("a...", (0, None)),
        ("Repeated[a, {2, 3}]", (2, Some(3))),
        ("Repeated[_, {0}]", (0, Some(0))),
        ("RepeatedNull[a, 2]", (0, Some(2))),
        ("Repeated[__, 2]", (1, None)),
        ("Repeated[_ | PatternSequence[_, _], 3]", (1, Some(6))),
        ("PatternSequence[_, __, a]", (3, None)),
        ("PatternSequence[]", (0, Some(0))),
        ("Except[a]", (1, Some(1))),
        ("Except[a, x_:0]", (1, Some(1))),
        ("Except[a, _ | PatternSequence[_]]", (1, Some(1))),
        ("Longest[x__] /; True", (1, None)),
        ("f[__, x_]", (1, Some(1))),
    ];
    for (src, expected) in cases {
        assert_eq!(len(src), *expected, "{src}");
    }
    // A call knows how many arguments it can have.
    let Node::Call { len, .. } = pattern("f[x_, y___, z_:1]").root else {
        panic!()
    };
    assert_eq!((len.min, len.max), (1, usize::MAX));
    let Node::Call { len, .. } = pattern("f[x_, Repeated[_, {1, 2}]]").root else {
        panic!()
    };
    assert_eq!((len.min, len.max), (2, 3));
}

#[test]
fn repeat_counts() {
    let count = |src: &str| match pattern(src).root {
        Node::Repeated { min, max, .. } => (min, (max != usize::MAX).then_some(max)),
        _ => panic!("{src}"),
    };
    // As in Mathematica: n is 1 to n for Repeated and 0 to n for
    // RepeatedNull; a list gives both bounds whatever the construct.
    assert_eq!(count("Repeated[a, 3]"), (1, Some(3)));
    assert_eq!(count("RepeatedNull[a, 3]"), (0, Some(3)));
    assert_eq!(count("RepeatedNull[a, {1, 2}]"), (1, Some(2)));
    assert_eq!(count("Repeated[a, {0, 2}]"), (0, Some(2)));
    assert_eq!(count("Repeated[a, {2}]"), (2, Some(2)));
    assert_eq!(count("Repeated[a, {2, Infinity}]"), (2, None));
    assert_eq!(count("Repeated[a, {2, DirectedInfinity[1]}]"), (2, None));
    assert_eq!(count("Repeated[a, Infinity]"), (1, None));
}

#[test]
fn associations_with_patterns_match_as_calls() {
    let mut rules = vec![Expr::normal(system::Rule, [expr("a"), expr("x_")])];
    let a = Expr::association(rules.clone()).unwrap();
    let p = Pattern::new(&a).unwrap();
    let Node::Call { head, args, .. } = &p.root else {
        panic!()
    };
    assert!(matches!(&**head, Node::Literal(h) if h.is_symbol(system::Association)));
    assert_eq!(args.len(), 1);
    assert_eq!(p.names(), [name("x")]);
    // Without a pattern, it is a literal.
    rules[0] = Expr::normal(system::Rule, [expr("a"), expr("1")]);
    assert!(
        Pattern::new(&Expr::association(rules).unwrap())
            .unwrap()
            .is_literal()
    );
}

#[test]
fn malformed_patterns() {
    let pattern_ = system::Pattern;
    let cases: &[(&str, (SymbolId, &str))] = &[
        ("Pattern[f[x], _]", (pattern_, "patvar")),
        ("Pattern[1, _]", (pattern_, "patvar")),
        ("Pattern[x]", (pattern_, "argr")),
        ("Pattern[x, _, _]", (pattern_, "argrx")),
        ("Blank[1, 2]", (system::Blank, "argt")),
        ("BlankSequence[1, 2]", (system::BlankSequence, "argt")),
        ("Verbatim[]", (system::Verbatim, "argx")),
        ("Verbatim[a, b]", (system::Verbatim, "argx")),
        ("HoldPattern[]", (system::HoldPattern, "argx")),
        ("Except[]", (system::Except, "argt")),
        ("Except[a, b, c]", (system::Except, "argt")),
        ("Optional[]", (system::Optional, "argt")),
        ("Optional[_, 1, 2]", (system::Optional, "argt")),
        ("PatternTest[_]", (system::PatternTest, "argr")),
        ("Condition[_]", (system::Condition, "argr")),
        ("Condition[_, True, 3]", (system::Condition, "argrx")),
        ("Repeated[]", (system::Repeated, "argt")),
        ("Longest[]", (system::Longest, "argt")),
        ("Repeated[a, -1]", (system::Repeated, "range")),
        ("Repeated[a, 1.5]", (system::Repeated, "range")),
        ("Repeated[a, x]", (system::Repeated, "range")),
        ("Repeated[a, {1, 2, 3}]", (system::Repeated, "range")),
        ("Repeated[a, {}]", (system::Repeated, "range")),
        ("Repeated[a, {3, 1}]", (system::Repeated, "order")),
        ("Repeated[a, 0]", (system::Repeated, "order")),
        ("Repeated[a, {Infinity}]", (system::Repeated, "order")),
        ("Except[b, __]", (system::Except, "lenmod")),
        ("Except[b, ___]", (system::Except, "lenmod")),
        ("Except[b, a..]", (system::Except, "lenmod")),
        ("Except[b, PatternSequence[]]", (system::Except, "lenmod")),
        (
            "Except[b, PatternSequence[_, _]]",
            (system::Except, "lenmod"),
        ),
        ("Except[b, a | __]", (system::Except, "lenmod")),
        ("f[x:(_:1)]", (system::General, "patop")),
        ("f[(x_:1)?IntegerQ]", (system::General, "patop")),
        ("f[Condition[x_:1, True]]", (system::General, "patop")),
        ("f[Optional[x_:1, 2]]", (system::General, "patop")),
        ("f[(x_:1)..]", (system::General, "patop")),
        ("f[Repeated[x_:1, 2]]", (system::General, "patop")),
        ("f[Longest[x__, 1]]", (system::Longest, "unavail")),
        ("f[Shortest[_, 2]]", (system::Shortest, "unavail")),
        ("f[x_, x__]", (pattern_, "patv")),
        ("f[x___, g[x_]]", (pattern_, "patv")),
        (
            "OrderlessPatternSequence[a, b]",
            (system::OrderlessPatternSequence, "unavail"),
        ),
        (
            "KeyValuePattern[{a -> _}]",
            (system::KeyValuePattern, "unavail"),
        ),
        // Found anywhere inside the pattern.
        ("f[a, g[Blank[1, 2]]]", (system::Blank, "argt")),
    ];
    for (src, tag) in cases {
        assert_eq!(error(src).tag(), *tag, "{src}");
    }
    // The error names the malformed construct.
    assert_eq!(
        *error("f[a, g[Blank[1, 2]]]").construct(),
        expr("Blank[1, 2]")
    );
    assert_eq!(
        error("f[x_, x__]").kind(),
        PatternErrorKind::MixedLength(name("x"))
    );
    // Other shapes under one name are checked against the values when
    // matching, as in Mathematica: f[x_, x:a..] matches f[a, a].
    for src in [
        "f[x_, x:a..]",
        "f[x:a, x_]",
        "f[x:PatternSequence[_], x_]",
        "f[x__, x__]",
    ] {
        pattern(src);
    }
}

#[test]
fn error_messages() {
    let message = |src: &str| error(src).to_string();
    assert_eq!(
        message("Verbatim[]"),
        "Verbatim called with 0 arguments; 1 argument is expected"
    );
    assert_eq!(
        message("Pattern[x]"),
        "Pattern called with 1 argument; 2 arguments are expected"
    );
    assert_eq!(
        message("Except[a, b, c]"),
        "Except called with 3 arguments; 1 or 2 arguments are expected"
    );
    assert_eq!(
        message("f[x_, x__]"),
        "name x used for both fixed and variable length patterns"
    );
}

#[test]
fn defaults() {
    let default = |src: &str, arg: usize| -> Option<(String, usize, usize)> {
        let Node::Call { args, .. } = pattern(src).root else {
            panic!("{src}")
        };
        let mut node = &args[arg].node;
        while let Node::Longest(p) | Node::Shortest(p) = node {
            node = p;
        }
        let Node::Optional { default, .. } = node else {
            panic!("{src}")
        };
        match default.as_ref()? {
            Default::Lookup {
                head,
                position,
                count,
            } => Some((head.name().short().to_string(), *position, *count)),
            Default::Value(_) => Some(("value".to_string(), 0, 0)),
        }
    };
    let lookup = |head: &str, i, n| Some((head.to_string(), i, n));
    assert_eq!(default("g[x_, y_., z_]", 1), lookup("g", 2, 3));
    assert_eq!(default("g[Longest[x_.]]", 0), lookup("g", 1, 1));
    assert_eq!(default("HoldPattern[g][x_.]", 0), lookup("g", 1, 1));
    // PatternSequence[p] is p.
    assert_eq!(default("g[PatternSequence[x_.]]", 0), lookup("g", 1, 1));
    assert_eq!(default("g[x_:1]", 0), Some(("value".to_string(), 0, 0)));
    // No symbol head to look up.
    assert_eq!(default("_[x_.]", 0), None);
    assert_eq!(default("g[1][x_.]", 0), None);
    // A default only where an element can be missing.
    assert!(matches!(pattern("x_:1").root, Node::Named { .. }));
    let Node::Call { args, .. } = pattern("f[Alternatives[x_:1, y_]]").root else {
        panic!()
    };
    let Node::Alternatives { alts, .. } = &args[0].node else {
        panic!()
    };
    assert!(matches!(alts[0], Node::Named { .. }));
}

#[test]
fn orders() {
    let order = |src: &str| {
        let Node::Call { args, .. } = pattern(src).root else {
            panic!("{src}")
        };
        args.iter().map(|i| i.order).collect::<Vec<_>>()
    };
    use Order::{Longest, Present, Shortest};
    assert_eq!(
        order("f[x__, y_:1, Longest[z___]]"),
        [Shortest, Present, Longest]
    );
    // Through a name, condition, repeat or alternative.
    assert_eq!(
        order("f[x : Longest[__], Longest[_] /; True, Longest[_].., a | Longest[_]]"),
        [Longest; 4]
    );
    // Shortest on an Optional: missing first.
    assert_eq!(order("f[Shortest[x_:1]]"), [Shortest]);
    // Inward, down into calls; the innermost wins.
    let Node::Longest(call) = pattern("Longest[f[x__, Shortest[y__], g[z__]]]").root else {
        panic!()
    };
    let Node::Call { args, .. } = *call else {
        panic!()
    };
    assert_eq!(args[0].order, Longest);
    assert_eq!(args[1].order, Shortest);
    let Node::Call { args: inner, .. } = &args[2].node else {
        panic!()
    };
    assert_eq!(inner[0].order, Longest);
    // Not outward through PatternSequence.
    assert_eq!(
        order("f[PatternSequence[Longest[x__], y_], z___]")[0],
        Shortest
    );
}

/// A room check that allows `n` levels in all.
pub(crate) fn budget(n: usize) -> impl Fn() -> bool {
    let left = core::cell::Cell::new(n);
    move || {
        let l = left.get();
        left.set(l.saturating_sub(1));
        l > 0
    }
}

#[test]
fn deep_patterns_run_out_of_room() {
    // A level for each part with a pattern in it: four calls and `_`.
    let p = expr("f[f[f[f[_]]]]");
    let e = Pattern::guarded(&p, &budget(4)).expect_err("too deep");
    assert_eq!(e.kind(), PatternErrorKind::TooDeep);
    assert_eq!(e.tag(), (system::General, "stack"));
    assert!(Pattern::guarded(&p, &budget(5)).is_ok());
    // Literal parts are not gone into.
    assert!(Pattern::guarded(&expr("f[x_, g[g[g[g[a]]]]]"), &budget(3)).is_ok());
    // A condition's test is a template.
    let e = Pattern::guarded(&expr("x_ /; g[g[x]]"), &budget(3)).expect_err("too deep");
    assert_eq!(e.kind(), PatternErrorKind::TooDeep);
}

/// `for_each_expr` gives every expression handle a pattern holds.
#[test]
fn every_expression_held_is_visited() {
    // `t$1` is temporary, so that a handle never given shows too.
    SymbolId::intern_temporary("Global`t$1").unwrap();
    for src in [
        "f[x_, t$1]",
        "f[x_, y_:t$1, z___t$1] /; x > t$1",
        "g[a_?(t$1), b:(_Integer | _t$1).., Except[t$1, c_]]",
        "h[Longest[x__], Shortest[y___t$1], PatternSequence[u_, t$1]]",
        "k[x_f, Optional[y_], Verbatim[t$1]] | k[x_, t$1]",
        "x_ /; Function[y, x + y + t$1][1] > 0",
    ] {
        let p = pattern(src);
        let missed = crate::test_util::unaccounted(|f| p.for_each_expr(f));
        assert!(missed.is_empty(), "{src}: {missed:?}");
    }
}
