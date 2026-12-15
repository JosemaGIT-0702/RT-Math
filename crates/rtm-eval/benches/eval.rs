// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of `rtm-eval`: the evaluation sequence on its own, before
//! definitions and arithmetic exist (RFC 0007, "Performance").
//!
//! Each input goes through a [`Kernel`], as programs use it, so the times
//! include the trip to the kernel's thread and back; `kernel::round_trip`
//! measures it alone. The kernel is handed a clone of each input, which
//! outlives the timing, as the held copies do in the Mathematica timings
//! (`ReleaseHold` on expressions read with `ToExpression[…, Hold]`): so
//! neither times freeing the input. (Allocations are not counted: most happen on the
//! kernel's thread, which an allocation profiler of the benchmark's own
//! thread does not see.) The expressions are built before the timing starts,
//! fresh for each run: an expression evaluated once is stamped and
//! returned at once after that (`descent::evaluated`).
//!
//! Results, and Mathematica's times on the same inputs, are in RFC 0007
//! ("Performance").

use std::hint::black_box;

use divan::Bencher;
use rtm_core::{Expr, SymbolId, system};
use rtm_eval::{Event, Input, Kernel};

fn main() {
    divan::main();
}

fn sym(name: &str) -> SymbolId {
    SymbolId::intern(&format!("Global`{name}")).unwrap()
}

fn int(i: usize) -> Expr {
    Expr::from(i64::try_from(i).unwrap())
}

/// `f[e(0), ..., e(n - 1)]`.
fn call(f: impl Into<Expr>, n: usize, e: impl Fn(usize) -> Expr) -> Expr {
    Expr::normal(f, (0..n).map(e))
}

/// A kernel, its session set up with `setup`.
fn kernel(setup: &str) -> Kernel {
    let kernel = Kernel::start().unwrap();
    for event in kernel.evaluate(setup) {
        assert!(matches!(event, Event::Result(_)), "{event:?}");
    }
    kernel
}

/// The events of evaluating `input`, returned so that they are dropped
/// after the timing.
fn evaluate(kernel: &Kernel, input: impl Into<Input>) -> Vec<Event> {
    kernel.evaluate(input).collect()
}

const SIZES: [usize; 2] = [1000, 100_000];

/// The kernel itself.
mod kernel {
    use super::*;

    /// A symbol, evaluated: the trip to the kernel's thread and back.
    #[divan::bench]
    fn round_trip(b: Bencher) {
        let kernel = kernel("");
        let x = Expr::symbol(sym("x"));
        b.bench(|| evaluate(&kernel, black_box(x.clone())));
    }
}

/// Evaluating expressions no rule applies to: the sequence's own cost.
mod descent {
    use super::*;

    /// `f[g[0], ..., g[n - 1]]`, never evaluated.
    #[divan::bench(args = SIZES)]
    fn fresh(b: Bencher, n: usize) {
        let kernel = kernel("");
        let (f, g) = (sym("f"), sym("g"));
        b.with_inputs(|| call(f, n, |i| Expr::normal(g, [int(i)])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// The same, evaluated before: the stamp returns it at once.
    #[divan::bench(args = SIZES)]
    fn evaluated(b: Bencher, n: usize) {
        let kernel = kernel("");
        let (f, g) = (sym("f"), sym("g"));
        let e = call(f, n, |i| Expr::normal(g, [int(i)]));
        evaluate(&kernel, e.clone());
        b.bench(|| evaluate(&kernel, black_box(e.clone())));
    }

    /// `f[f[…f[0]…]]`, `n` deep, never evaluated.
    #[divan::bench(args = [1000, 10_000, 100_000])]
    fn deep(b: Bencher, n: usize) {
        let kernel = kernel("");
        let f = sym("f");
        b.with_inputs(|| (0..n).fold(int(0), |e, _| Expr::normal(f, [e])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `f[g[0], ..., g[n - 1]]` as text: read with spans, then evaluated.
    #[divan::bench(args = SIZES)]
    fn source(b: Bencher, n: usize) {
        let kernel = kernel("");
        let items: Vec<String> = (0..n).map(|i| format!("g[{i}]")).collect();
        let text = format!("f[{}]", items.join(", "));
        b.bench(|| evaluate(&kernel, black_box(text.as_str())));
    }
}

/// What `Flat`, `Orderless` and `Listable` do to a call.
mod attributes {
    use super::*;

    /// `li[{0, ..., n - 1}]` with `li` `Listable`: `n` calls made and
    /// evaluated.
    #[divan::bench(args = SIZES)]
    fn listable(b: Bencher, n: usize) {
        let kernel = kernel("SetAttributes[li, Listable]");
        let li = sym("li");
        b.with_inputs(|| Expr::normal(li, [call(system::List, n, int)]))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `or[…]` with `or` `Orderless`, its `n` integers shuffled.
    #[divan::bench(args = SIZES)]
    fn orderless(b: Bencher, n: usize) {
        let kernel = kernel("SetAttributes[or, Orderless]");
        let or = sym("or");
        b.with_inputs(|| call(or, n, |i| int(i * 7919 % n)))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `fl[fl[0, 1], fl[2, 3], …]` with `fl` `Flat`: `n` integers.
    #[divan::bench(args = SIZES)]
    fn flat(b: Bencher, n: usize) {
        let kernel = kernel("SetAttributes[fl, Flat]");
        let fl = sym("fl");
        let pair = move |i: usize| Expr::normal(fl, [int(2 * i), int(2 * i + 1)]);
        b.with_inputs(|| call(fl, n / 2, pair))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}

/// Calls of built-in functions.
mod builtins {
    use super::*;

    /// `{Attributes[f], …}`, `n` calls.
    #[divan::bench(args = SIZES)]
    fn attributes(b: Bencher, n: usize) {
        let kernel = kernel("");
        let one = Expr::normal(system::Attributes, [Expr::symbol(sym("f"))]);
        b.with_inputs(|| call(system::List, n, |_| one.clone()))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `{Attributes[1], …}`, `n` calls that fail: `n` failures, three
    /// messages printed and `General::stop`.
    #[divan::bench(args = SIZES)]
    fn failing(b: Bencher, n: usize) {
        let kernel = kernel("");
        let one = Expr::normal(system::Attributes, [int(1)]);
        b.with_inputs(|| call(system::List, n, |_| one.clone()))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}
