// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of `rtm-pattern`: analyzing patterns, matching them without
//! evaluation, and putting the values of their names into a right side.
//!
//! The expressions are built as the parser gives them, unevaluated, so
//! that only matching is timed.

use std::hint::black_box;
use std::ops::ControlFlow::{Break, Continue};

use divan::{AllocProfiler, Bencher};
use rtm_core::{Expr, SymbolId};
use rtm_lang::{Contexts, parse};
use rtm_pattern::{NoEvaluation, Pattern, Template};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

fn expr(src: &str) -> Expr {
    parse(src, &Contexts::default()).unwrap()
}

fn pattern(src: &str) -> Pattern {
    Pattern::new(&expr(src)).unwrap()
}

/// `f[e(0), ..., e(n - 1)]`.
fn call(n: usize, e: impl Fn(usize) -> Expr) -> Expr {
    let f = SymbolId::intern("Global`f").unwrap();
    Expr::normal(f, (0..n).map(e))
}

/// The number of matches of `p` against `e`.
fn count(p: &Pattern, e: &Expr) -> usize {
    let mut n = 0;
    let _ = p.for_each_match(e, &mut NoEvaluation, |_| {
        n += 1;
        Continue::<()>(())
    });
    n
}

/// Analysis (`Pattern::new`).
mod analysis {
    use super::*;

    #[divan::bench(args = [
        "f[x_]",
        "f[x_Integer, y_:0, z___]",
        "f[g[x_, y__], h[x_, _?NumberQ], (a | b)..] /; x > 0",
    ])]
    fn new(b: Bencher, src: &str) {
        let e = expr(src);
        b.bench(|| Pattern::new(black_box(&e)));
    }
}

/// Patterns with a single way to match.
mod single {
    use super::*;

    /// `f[_Integer..]`: the loop of single-element repeats.
    #[divan::bench(args = [10, 1000, 100_000])]
    fn integers(b: Bencher, n: usize) {
        let p = pattern("f[_Integer..]");
        let e = call(n, |i| Expr::from(i64::try_from(i).unwrap()));
        b.bench(|| p.matches(black_box(&e), &mut NoEvaluation));
    }

    /// `f[x_, y_, g[z_]]` on `f[1, 2, g[3]]`, a typical definition.
    #[divan::bench]
    fn definition(b: Bencher) {
        let p = pattern("f[x_, y_, g[z_]]");
        let e = expr("f[1, 2, g[3]]");
        b.bench(|| p.matches(black_box(&e), &mut NoEvaluation));
    }

    /// The first match of `f[x_, y__]`, with its bindings.
    #[divan::bench(args = [10, 1000])]
    fn first_binding(b: Bencher, n: usize) {
        let p = pattern("f[x_, y__]");
        let e = call(n, |i| Expr::from(i64::try_from(i).unwrap()));
        b.bench(|| {
            p.for_each_match(black_box(&e), &mut NoEvaluation, |b| {
                Break(b.iter().count())
            })
        });
    }
}

/// Patterns that search: every match is enumerated.
mod search {
    use super::*;

    /// `f[x__, y__]`: n - 1 matches.
    #[divan::bench(args = [10, 100, 1000])]
    fn split(b: Bencher, n: usize) {
        let p = pattern("f[x__, y__]");
        let e = call(n, |_| expr("a"));
        b.bench(|| count(&p, black_box(&e)));
    }

    /// `f[___, a, ___]` with `a` last: n - 1 failed tries first.
    #[divan::bench(args = [10, 100, 1000])]
    fn find(b: Bencher, n: usize) {
        let p = pattern("f[___, a, ___]");
        let e = call(n, |i| expr(if i + 1 == n { "a" } else { "b" }));
        b.bench(|| p.matches(black_box(&e), &mut NoEvaluation));
    }

    /// `f[x__, x__]`: the halves of a sequence, compared.
    #[divan::bench(args = [10, 100, 1000])]
    fn halves(b: Bencher, n: usize) {
        let p = pattern("f[x__, x__]");
        let e = call(n, |i| Expr::from(i64::try_from(i % (n / 2)).unwrap()));
        b.bench(|| count(&p, black_box(&e)));
    }

    /// `f[(x : PatternSequence[_, _])..]`: a named repeat, one level per
    /// repetition.
    #[divan::bench(args = [10, 100])]
    fn named_repeat(b: Bencher, n: usize) {
        let p = pattern("f[(x : PatternSequence[_, a])..]");
        let e = call(n, |i| expr(if i % 2 == 1 { "a" } else { "b" }));
        b.bench(|| p.matches(black_box(&e), &mut NoEvaluation));
    }
}

/// Right sides (`Template`).
mod templates {
    use super::*;

    /// `g[x, h[y], x]` with `y` a sequence of n elements.
    #[divan::bench(args = [1, 100])]
    fn instantiate(b: Bencher, n: usize) {
        let p = pattern("f[x_, y___]");
        let t = Template::new(&expr("g[x, h[y], x, {1, 2, 3}]"), p.names());
        let e = call(n + 1, |i| Expr::from(i64::try_from(i).unwrap()));
        b.bench(|| {
            p.for_each_match(black_box(&e), &mut NoEvaluation, |b| {
                Break(t.instantiate(b))
            })
        });
    }

    /// Preparing a right side with a scoping construct to rename.
    #[divan::bench]
    fn new(b: Bencher) {
        let p = pattern("f[x_, y_]");
        let rhs = expr("Function[z, Module[{w = z}, x + w + y + {1, 2, 3}]]");
        b.bench(|| Template::new(black_box(&rhs), p.names()));
    }
}
