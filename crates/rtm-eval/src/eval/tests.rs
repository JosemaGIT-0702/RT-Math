// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::thread;
use std::time::Duration;

use rtm_core::{Expr, SymbolId, system};

use super::*;
use crate::builtins::{Function, Outcome};
use crate::kernel::{Event, Input, Kernel};
use crate::testing::{failure, run};

/// Built-ins for these tests, in ``Global` ``.
pub(crate) fn builtin(id: SymbolId) -> Option<Function> {
    let name = id.name();
    if name.context() != "Global`" {
        return None;
    }
    Some(match name.short() {
        "testDown" => test_down,
        "testNest" => test_nest,
        "testBusy" => test_busy,
        "testHead" => test_head,
        "testNone" => |_, _| Ok(Outcome::Unevaluated),
        "testInt" => super::host::tests::test_int,
        "testMatchQ" => super::host::tests::test_match_q,
        "testRules" => super::host::tests::test_rules,
        "testSteps" => super::host::tests::test_steps,
        _ => return None,
    })
}

fn int(e: &Expr) -> i64 {
    e.as_number()
        .and_then(|n| n.as_integer())
        .and_then(|i| i.to_i64())
        .expect("an integer")
}

fn global(short: &str) -> Expr {
    Expr::symbol(SymbolId::intern(&format!("Global`{short}")).unwrap())
}

/// `testDown[n]` is `testDown[n - 1]`, and `testDown[0]` is 0: a tail
/// call, for `$IterationLimit`.
fn test_down(_: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    let n = int(&e.args()[0]);
    Ok(Outcome::Value(if n == 0 {
        Expr::from(0)
    } else {
        Expr::normal(e.head().unwrap().clone(), [Expr::from(n - 1)])
    }))
}

/// `testNest[n]` is `w[testNest[n - 1]]`, and `testNest[0]` is 0: a
/// recursion, for `$RecursionLimit`.
fn test_nest(_: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    let n = int(&e.args()[0]);
    Ok(Outcome::Value(if n == 0 {
        Expr::from(0)
    } else {
        let inner = Expr::normal(e.head().unwrap().clone(), [Expr::from(n - 1)]);
        Expr::normal(global("w"), [inner])
    }))
}

/// `testBusy[]` runs until aborted.
fn test_busy(ev: &mut Evaluator<'_>, _: &Expr) -> Result<Outcome> {
    loop {
        ev.check_abort()?;
        thread::sleep(Duration::from_millis(1));
    }
}

/// `testHead[x]` is the head of `x` as the built-in sees it.
fn test_head(_: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    Ok(match e.args().first().and_then(Expr::head) {
        Some(head) => Outcome::Value(head.clone()),
        None => Outcome::Unevaluated,
    })
}

/// The value of `input`, a single statement, printed briefly.
fn value(kernel: &Kernel, input: impl Into<Input>) -> String {
    let mut values = run(kernel, input).values;
    assert_eq!(values.len(), 1, "{values:?}");
    values.remove(0)
}

/// `(input, value)`: Mathematica's values, checked with `1 + 1` where
/// `(a; b)` stands here (there is no arithmetic yet).
const CASES: &[(&str, &str)] = &[
    // Holding and Evaluate.
    ("Hold[(a; b)]", "Hold[a; b]"),
    ("Hold[Evaluate[(a; b)]]", "Hold[b]"),
    ("Hold[f[Evaluate[(a; b)]]]", "Hold[f[Evaluate[a; b]]]"),
    (
        "HoldComplete[Evaluate[(a; b)]]",
        "HoldComplete[Evaluate[a; b]]",
    ),
    ("Hold[Evaluate[(a; b), (c; d)]]", "Hold[b, d]"),
    ("Hold[Evaluate[Sequence[(a; b), c]]]", "Hold[b, c]"),
    ("Hold[Evaluate[Evaluate[(a; b)]]]", "Hold[b]"),
    ("f[Evaluate[(a; b)]]", "f[b]"),
    ("Evaluate[(a; b)]", "b"),
    ("Hold[Evaluate[]]", "Hold[]"),
    ("f[Evaluate[]]", "f[]"),
    ("{Evaluate[]}", "{}"),
    ("a :> Evaluate[(b; c)]", "a :> c"),
    ("(a; b) :> (c; d)", "b :> (c; d)"),
    // Heads.
    ("f[(a; b)][(c; d)]", "f[b][d]"),
    ("Hold[(a; b)][(c; d)]", "Hold[a; b][d]"),
    ("(f; Hold)[(a; b)]", "Hold[a; b]"),
    // Unevaluated.
    ("f[Unevaluated[(a; b)]]", "f[Unevaluated[a; b]]"),
    ("f[Unevaluated[(a; b)], (c; d)]", "f[Unevaluated[a; b], d]"),
    ("Hold[Unevaluated[(a; b)]]", "Hold[Unevaluated[a; b]]"),
    (
        "Hold[Evaluate[Unevaluated[(a; b)]]]",
        "Hold[Unevaluated[a; b]]",
    ),
    ("f[Evaluate[Unevaluated[(a; b)]]]", "f[b]"),
    (
        "f[Unevaluated[Unevaluated[(a; b)]]]",
        "f[Unevaluated[Unevaluated[a; b]]]",
    ),
    ("testHead[Unevaluated[g[a]]]", "g"),
    ("testHead[Unevaluated[Unevaluated[g[a]]]]", "Unevaluated"),
    ("testNone[Unevaluated[g[a]]]", "testNone[Unevaluated[g[a]]]"),
    ("Unevaluated[f][(a; b)]", "Unevaluated[f][b]"),
    // Sequences.
    ("f[Sequence[a, b], c]", "f[a, b, c]"),
    ("Hold[Sequence[a, b]]", "Hold[a, b]"),
    (
        "HoldComplete[Sequence[a, b]]",
        "HoldComplete[Sequence[a, b]]",
    ),
    ("f[Sequence[]]", "f[]"),
    ("{Sequence[]}", "{}"),
    ("{Sequence[a, b]}", "{a, b}"),
    ("f[Evaluate[Sequence[a, b]]]", "f[a, b]"),
    (
        "f[a, Unevaluated[Sequence[b, c]]]",
        "f[a, Unevaluated[Sequence[b, c]]]",
    ),
    ("Hold[f[Sequence[a, b]]]", "Hold[f[Sequence[a, b]]]"),
    (
        "f[Unevaluated[Sequence[a, b]]]",
        "f[Unevaluated[Sequence[a, b]]]",
    ),
    ("Sequence[f][(a; b)]", "Sequence[f][b]"),
    // CompoundExpression holds its parts but splices sequences.
    ("f[(a; Sequence[b, c])]", "f[c]"),
    ("a -> Sequence[b, c]", "a -> Sequence[b, c]"),
    // CompoundExpression.
    ("(a; b; c)", "c"),
    ("a;", "Null"),
    ("CompoundExpression[]", "Null"),
];

#[test]
fn evaluates_as_mathematica() {
    let kernel = Kernel::start().unwrap();
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(input, expected)| {
            let got = value(&kernel, input);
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

#[test]
fn iteration_limit() {
    let kernel = Kernel::start().unwrap();
    // testDown[n] applies n + 1 rules; the first evaluation counts too.
    let itlim = failure("$IterationLimit", "itlim", "4096");
    assert_eq!(value(&kernel, "testDown[4094]"), "0");
    let stopped = run(&kernel, "testDown[4095]");
    assert_eq!(stopped.values, [itlim.as_str()]);
    assert_eq!(
        stopped.messages,
        ["$IterationLimit::itlim: Iteration limit of 4096 exceeded."]
    );
    // A limit ends the whole statement, not only the expression.
    assert_eq!(value(&kernel, "f[testDown[5000], testDown[1]]"), itlim);
    // Each expression has its own count.
    assert_eq!(value(&kernel, "{testDown[4000], testDown[4000]}"), "{0, 0}");
}

#[test]
fn recursion_limit() {
    let kernel = Kernel::start().unwrap();
    // One level per call whose result nests the next.
    let nested = value(&kernel, "testNest[1024]");
    assert!(nested.starts_with("w[w["), "{nested}");
    let reclim = failure("$RecursionLimit", "reclim", "1024");
    let stopped = run(&kernel, "testNest[1025]");
    assert_eq!(stopped.values, [reclim.as_str()]);
    assert_eq!(
        stopped.messages,
        ["$RecursionLimit::reclim: Recursion depth of 1024 exceeded."]
    );
    // Tail calls do not nest.
    assert_eq!(value(&kernel, "testDown[3000]"), "0");
    // CompoundExpression evaluates its parts one level deeper.
    let mut deep = global("a");
    for _ in 0..1100 {
        deep = Expr::normal(system::CompoundExpression, [global("x"), deep]);
    }
    assert_eq!(value(&kernel, deep), reclim);
}

#[test]
fn deep_expressions() {
    let kernel = Kernel::start().unwrap();
    // Plain descent costs no recursion level, as in Mathematica.
    let f = global("f");
    let mut e = Expr::from(1);
    for _ in 0..100_000 {
        e = Expr::normal(f.clone(), [e]);
    }
    let events: Vec<Event> = kernel.evaluate(e.clone()).collect();
    let [Event::Result(same)] = events.as_slice() else {
        panic!()
    };
    assert_eq!(same, &e);
    // Deeper than the stack allows: a Failure, not a crash.
    for _ in 0..2_900_000 {
        e = Expr::normal(f.clone(), [e]);
    }
    let stopped = run(&kernel, e);
    assert_eq!(stopped.values, [failure("General", "stack", "").as_str()]);
    assert_eq!(
        stopped.messages,
        ["General::stack: The evaluation nests too deeply for the kernel's stack."]
    );
}

#[test]
fn aborts() {
    let kernel = Kernel::start().unwrap();
    let handle = kernel.abort_handle();
    let evaluation = kernel.evaluate("f[testBusy[]]; g");
    thread::sleep(Duration::from_millis(50));
    handle.abort();
    let events: Vec<Event> = evaluation.collect();
    let [Event::Result(aborted)] = events.as_slice() else {
        panic!()
    };
    assert!(aborted.is_symbol(system::DollarAborted));
    // The next input runs.
    assert_eq!(value(&kernel, "(a; b)"), "b");
}

#[test]
fn evaluated_expressions_are_stamped() {
    let kernel = Kernel::start().unwrap();
    let e = rtm_lang::parse("f[g[a], {b}]", &rtm_lang::Contexts::default()).unwrap();
    let events: Vec<Event> = kernel.evaluate(e.clone()).collect();
    let [Event::Result(same)] = events.as_slice() else {
        panic!()
    };
    // Nothing changed: the same node, not a copy.
    assert!(Expr::ptr_eq(same, &e));
}
