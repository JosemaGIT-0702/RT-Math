// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of `rtm-eval` (RFC 0007, "Performance"): the evaluation
//! sequence on its own, then definitions, symbolic recursion, replacement
//! and the matching functions, then pure functions, scoping constructs,
//! `Expand` and arithmetic.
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

/// `f[f[…f[x]…]]`, `n` deep.
fn nest(f: SymbolId, n: usize, x: Expr) -> Expr {
    (0..n).fold(x, |e, _| Expr::normal(f, [e]))
}

/// `text`, read: a fresh expression, never evaluated.
fn read(text: &str) -> Expr {
    rtm_lang::parse(text, &rtm_lang::Contexts::default()).unwrap()
}

/// `pieces` joined into one compound expression, as text.
fn statements(pieces: impl Iterator<Item = String>) -> String {
    pieces.collect::<Vec<_>>().join("; ")
}

/// Definitions applied.
mod definitions {
    use super::*;

    /// `{f[0], …, f[n − 1]}` with `f[i] = i` for each: a lookup in the
    /// table of literal definitions.
    #[divan::bench(args = SIZES)]
    fn literal(b: Bencher, n: usize) {
        let kernel = kernel(&statements((0..n).map(|i| format!("f[{i}] = {i}"))));
        let f = sym("f");
        b.with_inputs(|| call(system::List, n, |i| Expr::normal(f, [int(i)])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// 1000 calls `f[hj[i]]`, `j = i mod k`, with `f[_hj] := j` for `k`
    /// heads: the pattern definitions tried in turn.
    #[divan::bench(args = [10, 100])]
    fn heads(b: Bencher, k: usize) {
        let kernel = kernel(&statements((0..k).map(|j| format!("f[_h{j}] := {j}"))));
        let f = sym("f");
        let heads: Vec<SymbolId> = (0..k).map(|j| sym(&format!("h{j}"))).collect();
        b.with_inputs(|| {
            call(system::List, 1000, |i| {
                Expr::normal(f, [Expr::normal(heads[i % k], [int(i)])])
            })
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `fp[s0, …, s(n − 1)]` for the `Flat` head `fp` with
    /// `fp[x_Integer, y_Integer] := g[x, y]`, which matches neither the call
    /// nor any part of it (Mathematica 15.0.1: 28 µs at 50, 64 µs at 100,
    /// 110 µs at 200).
    #[divan::bench(args = [50, 100, 200])]
    fn flat_parts(b: Bencher, n: usize) {
        let kernel = kernel("SetAttributes[fp, Flat]; fp[x_Integer, y_Integer] := g[x, y]");
        let fp = sym("fp");
        let symbols: Vec<SymbolId> = (0..n).map(|i| sym(&format!("s{i}"))).collect();
        b.with_inputs(|| Expr::normal(fp, symbols.iter().map(|&s| Expr::symbol(s))))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// Making `n` definitions `f[x_, _hj] := j`, each compared with those
    /// made before to find its place, then clearing them.
    #[divan::bench(args = [100, 1000])]
    fn define(b: Bencher, n: usize) {
        let kernel = kernel("");
        let text = format!(
            "{}; ClearAll[f]",
            statements((0..n).map(|j| format!("f[x_, _h{j}] := {j}")))
        );
        b.with_inputs(|| read(&text))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}

/// Recursion through definitions, on symbolic data.
mod recursion {
    use super::*;

    /// `plus[s[s[…z…]], z]` with `plus[z, y_] := y` and
    /// `plus[s[x_], y_] := s[plus[x, y]]`: `n` nested calls.
    #[divan::bench(args = [1000, 10_000])]
    fn nested(b: Bencher, n: usize) {
        let kernel = kernel(
            "$RecursionLimit = 100000; plus[z, y_] := y; \
             plus[s[x_], y_] := s[plus[x, y]]",
        );
        let (plus, s, z) = (sym("plus"), sym("s"), Expr::symbol(sym("z")));
        b.with_inputs(|| Expr::normal(plus, [nest(s, n, z.clone()), z.clone()]))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `len[c[0, c[1, …nil…]], z]` with `len[nil, k_] := k` and
    /// `len[c[_, t_], k_] := len[t, s[k]]`: `n` tail calls.
    #[divan::bench(args = [1000, 10_000])]
    fn tail(b: Bencher, n: usize) {
        let kernel = kernel(
            "$IterationLimit = Infinity; len[nil, k_] := k; \
             len[c[_, t_], k_] := len[t, s[k]]",
        );
        let (len, c) = (sym("len"), sym("c"));
        let list = move || {
            (0..n).rev().fold(Expr::symbol(sym("nil")), |t, i| {
                Expr::normal(c, [int(i), t])
            })
        };
        b.with_inputs(|| Expr::normal(len, [list(), Expr::symbol(sym("z"))]))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}

/// Replacement with rules.
mod replace {
    use super::*;

    /// `{f[0], …, f[n − 1]} /. f[x_] :> g[x]`.
    #[divan::bench(args = SIZES)]
    fn all(b: Bencher, n: usize) {
        let kernel = kernel("");
        let f = sym("f");
        b.with_inputs(|| {
            let list = call(system::List, n, |i| Expr::normal(f, [int(i)]));
            Expr::normal(system::ReplaceAll, [list, read("f[x_] :> g[x]")])
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `{f[0], …, f[999]} /. {f[0] -> 0, …, f[k − 1] -> k − 1}`: literal
    /// rules tried in turn.
    #[divan::bench(args = [10, 100])]
    fn literal(b: Bencher, k: usize) {
        let kernel = kernel("");
        let rules = format!(
            "{{{}}}",
            (0..k)
                .map(|i| format!("f[{i}] -> {i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let f = sym("f");
        b.with_inputs(|| {
            let list = call(system::List, 1000, |i| Expr::normal(f, [int(i)]));
            Expr::normal(system::ReplaceAll, [list, read(&rules)])
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `plus[s[…z…], s[…z…]] //. {plus[z, y_] :> y,
    /// plus[s[x_], y_] :> s[plus[x, y]]}`, both `n` deep: `n + 1` passes.
    #[divan::bench(args = [100, 1000])]
    fn repeated(b: Bencher, n: usize) {
        let kernel = kernel("");
        let rules = "{plus[z, y_] :> y, plus[s[x_], y_] :> s[plus[x, y]]}";
        let (plus, s, z) = (sym("plus"), sym("s"), Expr::symbol(sym("z")));
        b.with_inputs(|| {
            let sum = Expr::normal(plus, [nest(s, n, z.clone()), nest(s, n, z.clone())]);
            Expr::normal(system::ReplaceRepeated, [sum, read(rules)])
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}

/// The matching functions.
mod matching {
    use super::*;

    /// `Cases[{f[0], g[1], f[2], …}, _f]`.
    #[divan::bench(args = SIZES)]
    fn cases(b: Bencher, n: usize) {
        let kernel = kernel("");
        let (f, g) = (sym("f"), sym("g"));
        let pattern = Expr::normal(system::Blank, [Expr::symbol(f)]);
        b.with_inputs(|| {
            let list = call(system::List, n, |i| {
                Expr::normal(if i % 2 == 0 { f } else { g }, [int(i)])
            });
            Expr::normal(system::Cases, [list, pattern.clone()])
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `Count[f[f[…f[0]…]], _f, Infinity]`, `n` deep.
    #[divan::bench(args = [1000, 10_000])]
    fn deep(b: Bencher, n: usize) {
        let kernel = kernel("");
        let f = sym("f");
        let pattern = Expr::normal(system::Blank, [Expr::symbol(f)]);
        let infinity = Expr::symbol(system::Infinity);
        b.with_inputs(|| {
            Expr::normal(
                system::Count,
                [nest(f, n, int(0)), pattern.clone(), infinity.clone()],
            )
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}

/// Pure functions applied.
mod functions {
    use super::*;

    /// `{fu[0], …, fu[n − 1]}` with `fu = Function[x, g[x, x]]`: a named
    /// parameter put in, per call.
    #[divan::bench(args = SIZES)]
    fn named(b: Bencher, n: usize) {
        let kernel = kernel("fu = Function[x, g[x, x]]");
        let fu = sym("fu");
        b.with_inputs(|| call(system::List, n, |i| Expr::normal(fu, [int(i)])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `{fs[0], …, fs[n − 1]}` with `fs = g[#, #] &`: slots filled, per
    /// call.
    #[divan::bench(args = SIZES)]
    fn slots(b: Bencher, n: usize) {
        let kernel = kernel("fs = g[#, #] &");
        let fs = sym("fs");
        b.with_inputs(|| call(system::List, n, |i| Expr::normal(fs, [int(i)])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}

/// Scoping constructs, one per call: values put in, temporary symbols
/// made and collected, variables cleared and given back.
mod scoping {
    use super::*;

    /// `{h[0], …, h[n − 1]}` with `h[x_] := scope[{y = x}, body]`.
    fn calls(b: Bencher, n: usize, scope: &str, body: &str) {
        let kernel = kernel(&format!("h[x_] := {scope}[{{y = x}}, {body}]"));
        let h = sym("h");
        b.with_inputs(|| call(system::List, n, |i| Expr::normal(h, [int(i)])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `With[{y = x}, g[y, y]]`: the value put in.
    #[divan::bench(args = SIZES)]
    fn with(b: Bencher, n: usize) {
        calls(b, n, "With", "g[y, y]");
    }

    /// `Module[{y = x}, g[y, y]]`: a temporary symbol with a value, made
    /// and put in, then collected after the statement.
    #[divan::bench(args = SIZES)]
    fn module(b: Bencher, n: usize) {
        calls(b, n, "Module", "g[y, y]");
    }

    /// `Module[{y = x}, Hold[y]]`: the temporary symbols outlive the
    /// statement, held by its value; each collection walks their
    /// definitions, and frees those of the run before.
    #[divan::bench(args = SIZES)]
    fn module_kept(b: Bencher, n: usize) {
        calls(b, n, "Module", "Hold[y]");
    }

    /// `Block[{y = x}, g[y, y]]`: `y` cleared, given a value, and given
    /// back what it had.
    #[divan::bench(args = SIZES)]
    fn block(b: Bencher, n: usize) {
        calls(b, n, "Block", "g[y, y]");
    }
}

/// `Expand`, the Phase 2 milestone (RFC 0007, "Performance"; Mathematica
/// 15.0.1 on the same machine: 14 µs, 1.75 ms and 11.5 ms).
mod expand {
    use super::*;

    /// `Expand[(a + b + …)^20]`, with `n` terms in the sum.
    #[divan::bench(args = [2, 4, 5])]
    fn power(b: Bencher, n: usize) {
        let kernel = kernel("");
        let names = ["a", "b", "c", "d", "e"];
        let sum = call(system::Plus, n, |i| Expr::symbol(sym(names[i])));
        let power = Expr::normal(system::Power, [sum, int(20)]);
        let e = Expr::normal(system::Expand, [power]);
        b.bench(|| evaluate(&kernel, black_box(e.clone())));
    }
}

/// Arithmetic (step 8f): the evaluator's overhead on small numbers, sums
/// and products of many terms, exact numbers and machine numbers.
mod arithmetic {
    use rtm_num::{Integer, Number, Rational, Real};

    use super::*;

    /// `fib[n]` with `fib[0] = 0; fib[1] = 1;
    /// fib[n_] := fib[n - 1] + fib[n - 2]`: about `2 fib[n + 1]` calls,
    /// each a dispatch and three additions of small integers.
    #[divan::bench(args = [15, 20])]
    fn fib(b: Bencher, n: usize) {
        let kernel = kernel("fib[0] = 0; fib[1] = 1; fib[n_] := fib[n - 1] + fib[n - 2]");
        let fib = sym("fib");
        b.with_inputs(|| Expr::normal(fib, [int(n)]))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `fibm[n]` remembering its values (`fibm[n_] := fibm[n] = …`), the
    /// definitions made afresh each time and cleared after: n definitions
    /// made, and additions of integers up to 0.7 n bits.
    #[divan::bench(args = [1000])]
    fn memo(b: Bencher, n: usize) {
        let kernel = kernel("$RecursionLimit = 100000");
        let text = format!(
            "fibm[0] = 0; fibm[1] = 1; \
             fibm[k_] := fibm[k] = fibm[k - 1] + fibm[k - 2]; fibm[{n}]; ClearAll[fibm]"
        );
        b.with_inputs(|| read(&text))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `x0 + x1 + … + x(n − 1)`, the terms out of order: sorting.
    #[divan::bench(args = SIZES)]
    fn terms(b: Bencher, n: usize) {
        let kernel = kernel("");
        let symbols: Vec<SymbolId> = (0..n).map(|i| sym(&format!("x{i}"))).collect();
        b.with_inputs(|| call(system::Plus, n, |i| Expr::symbol(symbols[i * 7919 % n])))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `0 x0 + 1 x1 + … + (n − 1) x(n mod 10)`: like terms collected into
    /// ten.
    #[divan::bench(args = SIZES)]
    fn like_terms(b: Bencher, n: usize) {
        let kernel = kernel("");
        let symbols: Vec<SymbolId> = (0..10).map(|i| sym(&format!("x{i}"))).collect();
        b.with_inputs(|| {
            call(system::Plus, n, |i| {
                Expr::normal(system::Times, [int(i), Expr::symbol(symbols[i % 10])])
            })
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `1 + 1/2 + … + 1/n`: a sum of rationals with a growing denominator.
    #[divan::bench(args = [1000])]
    fn harmonic(b: Bencher, n: usize) {
        let kernel = kernel("");
        let terms: Vec<Expr> = (1..=n)
            .map(|i| {
                let i = Integer::from(i64::try_from(i).unwrap());
                Expr::number(Number::from(Rational::new(Integer::from(1), i).unwrap()))
            })
            .collect();
        b.with_inputs(|| Expr::normal(system::Plus, terms.iter().cloned()))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `1 2 … n`: a product of integers, `n!`.
    #[divan::bench(args = [1000])]
    fn factorial(b: Bencher, n: usize) {
        let kernel = kernel("");
        b.with_inputs(|| call(system::Times, n, |i| int(i + 1)))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `{Sqrt[1], …, Sqrt[n]}`: square roots in their normal form, square
    /// factors out.
    #[divan::bench(args = [1000])]
    fn roots(b: Bencher, n: usize) {
        let kernel = kernel("");
        b.with_inputs(|| {
            call(system::List, n, |i| {
                Expr::normal(system::Sqrt, [int(i + 1)])
            })
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `Sqrt[10^k + 1]` and `Sqrt[(10^k + 1)^2 2]`: the trial division of a
    /// large integer for its square factors.
    #[divan::bench(args = [20, 40])]
    fn big_root(b: Bencher, k: usize) {
        let kernel = kernel("");
        let text = format!("{{Sqrt[10^{k} + 1], Sqrt[(10^{k} + 1)^2 2]}}");
        b.with_inputs(|| read(&text))
            .bench_refs(|e| evaluate(&kernel, e.clone()));
    }

    /// `Sin[{0., 1/n, …}]` over n machine numbers, `Listable`.
    #[divan::bench(args = SIZES)]
    fn machine(b: Bencher, n: usize) {
        let kernel = kernel("");
        #[allow(clippy::cast_precision_loss)]
        let numbers: Vec<Expr> = (0..n)
            .map(|i| Expr::number(Number::from(Real::from_f64(i as f64 / n as f64).unwrap())))
            .collect();
        b.with_inputs(|| {
            let list = Expr::normal(system::List, numbers.iter().cloned());
            Expr::normal(system::Sin, [list])
        })
        .bench_refs(|e| evaluate(&kernel, e.clone()));
    }
}
