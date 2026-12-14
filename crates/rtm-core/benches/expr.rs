// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of `rtm-core`: the symbol table, building expressions,
//! associations, and the operations a huge sum needs (compare, hash, sort,
//! drop).
//!
//! Some groups time a prototype next to the real code, to settle questions
//! RFC 0001 left to benchmarks: whether small argument lists should live
//! inside the node, and whether symbols should store a name prefix for
//! faster comparison. Benchmarks with several threads are in `threads.rs`,
//! without the allocation profiler, which would distort them.

use std::collections::HashSet;
use std::hint::black_box;

use divan::{AllocProfiler, Bencher};
use rtm_core::{Expr, SymbolId, system};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

fn id(name: &str) -> SymbolId {
    SymbolId::intern(&format!("Bench`{name}")).unwrap()
}

fn sym(name: &str) -> Expr {
    Expr::symbol(id(name))
}

/// The symbol table.
mod symbols {
    use super::*;

    /// The name of a symbol: a lock-free read and an `Arc` clone.
    #[divan::bench]
    fn name(b: Bencher) {
        let x = id("x");
        b.bench_local(|| black_box(x).name());
    }

    /// Comparing two symbols by name. Names sharing a long prefix are the
    /// worst case for a string comparison.
    #[divan::bench(args = ["short", "long_prefix"])]
    fn cmp_by_name(b: Bencher, kind: &str) {
        let (x, y) = match kind {
            "short" => (id("a"), id("b")),
            _ => (id("coefficientTerm17"), id("coefficientTerm18")),
        };
        b.bench_local(|| black_box(x).cmp_by_name(black_box(y)));
    }

    /// Making and dropping a symbol node. A temporary symbol's node also
    /// counts itself in the table, twice (RFC 0001, "Symbols").
    #[divan::bench(args = ["ordinary", "temporary"])]
    fn node(b: Bencher, kind: &str) {
        let x = match kind {
            "ordinary" => id("x"),
            _ => SymbolId::intern_temporary("Bench`x$1").unwrap(),
        };
        b.bench_local(|| Expr::symbol(black_box(x)));
    }

    /// What `Module` will pay for a local variable, without the evaluator:
    /// a new temporary symbol, a node of it, dropping the node and releasing
    /// the symbol, whose id the next round takes again. Releasing forgets
    /// the name, so every round can use the same one.
    #[divan::bench]
    fn temporary_cycle(b: Bencher) {
        b.bench_local(|| {
            let t = SymbolId::intern_temporary(black_box("Bench`cycle$1")).unwrap();
            drop(Expr::symbol(t));
            t.release().unwrap();
        });
    }
}

/// Building expressions, and the prototypes for RFC 0001's open questions.
mod construct {
    use super::*;

    /// `f[x, y]` from existing parts: the node, the argument array and the
    /// hash.
    #[divan::bench]
    fn normal_2_args(b: Bencher) {
        let (f, x, y) = (sym("f"), sym("x"), sym("y"));
        b.bench_local(|| Expr::normal(f.clone(), [x.clone(), y.clone()]));
    }

    /// `f[x1, ..., x8]`.
    #[divan::bench]
    fn normal_8_args(b: Bencher) {
        let f = sym("f");
        let xs: Vec<Expr> = (0..8).map(|i| sym(&format!("x{i}"))).collect();
        b.bench_local(|| Expr::normal(f.clone(), xs.iter().cloned()));
    }

    /// Only the separate argument array of `f[x, y]` (allocate, fill, free):
    /// what storing small argument lists inside the node would save.
    #[divan::bench]
    fn args_array_alone(b: Bencher) {
        let (f, x, y) = (sym("f"), sym("x"), sym("y"));
        b.bench_local(|| vec![f.clone(), x.clone(), y.clone()].into_boxed_slice());
    }
}

/// Associations: building them from rules, and looking keys up (a scan
/// below 9 rules, the hash index from there on).
mod association {
    use super::*;

    /// `"k0" -> 0, "k1" -> 1, ...`: string keys, as in `Failure` and most
    /// data.
    fn rules(n: usize) -> Vec<Expr> {
        (0..n)
            .map(|i| {
                let key = Expr::string(format!("k{i}"));
                Expr::normal(system::Rule, [key, Expr::from(i as i64)])
            })
            .collect()
    }

    #[divan::bench(args = [4, 16, 1000, 100_000])]
    fn build(b: Bencher, n: usize) {
        let rules = rules(n);
        b.bench_local(|| Expr::association(rules.iter().cloned()).unwrap());
    }

    /// Looking up every key once, from separately built key expressions.
    #[divan::bench(args = [4, 16, 1000, 100_000])]
    fn lookup_each(b: Bencher, n: usize) {
        let e = Expr::association(rules(n)).unwrap();
        let keys: Vec<Expr> = (0..n).map(|i| Expr::string(format!("k{i}"))).collect();
        b.counter(divan::counter::ItemsCount::new(n))
            .bench_local(|| {
                let a = black_box(&e).as_association().unwrap();
                keys.iter().filter(|k| a.position(k).is_some()).count()
            });
    }
}

/// A sum of `N` terms `c * x^k * y_j`, the shape of a large expanded result.
mod big_sum {
    use super::*;

    const N: usize = 100_000;

    fn terms() -> Vec<Expr> {
        let x = sym("x");
        let ys: Vec<Expr> = (0..50).map(|j| sym(&format!("y{j}"))).collect();
        (0..N)
            .map(|i| {
                let power =
                    Expr::normal(system::Power, [x.clone(), Expr::from((i % 7) as i64 + 2)]);
                let c = Expr::from((i as i64 * 7919) % 100_003 - 50_000);
                Expr::normal(system::Times, [c, power, ys[i % 50].clone()])
            })
            .collect()
    }

    fn sum() -> Expr {
        Expr::normal(system::Plus, terms())
    }

    /// Building all terms and the sum: time, allocations and bytes.
    #[divan::bench]
    fn build(b: Bencher) {
        b.bench_local(sum);
    }

    /// Dropping the whole sum (with the loop-based drop).
    #[divan::bench]
    fn drop_sum(b: Bencher) {
        b.with_inputs(sum).bench_local_values(drop);
    }

    /// `==` on two equal sums built separately: walks every node.
    #[divan::bench]
    fn eq_equal(b: Bencher) {
        let (s, t) = (sum(), sum());
        b.bench_local(|| black_box(&s) == black_box(&t));
    }

    /// `==` on sums differing in one term: the hash answers at once.
    #[divan::bench]
    fn eq_different(b: Bencher) {
        let s = sum();
        let mut ts = terms();
        ts[N - 1] = sym("z");
        let t = Expr::normal(system::Plus, ts);
        b.bench_local(|| black_box(&s) == black_box(&t));
    }

    /// Inserting every term into a hash set (collecting like terms).
    #[divan::bench]
    fn hash_set(b: Bencher) {
        let ts = terms();
        b.bench_local(|| ts.iter().cloned().collect::<HashSet<Expr>>());
    }

    /// Sorting the terms into canonical order (what `Orderless` needs).
    #[divan::bench]
    fn sort_terms(b: Bencher) {
        let ts = terms();
        b.with_inputs(|| ts.clone()).bench_local_refs(|v| v.sort());
    }

    /// Sorting `N` symbols by name, as the canonical order does...
    #[divan::bench]
    fn sort_symbols_by_name(b: Bencher) {
        let syms: Vec<Expr> = (0..N)
            .map(|i| sym(&format!("s{}", (i * 7919) % N)))
            .collect();
        b.with_inputs(|| syms.clone())
            .bench_local_refs(|v| v.sort());
    }

    /// ...and by an 8-byte key computed in advance: the best case for
    /// storing a name prefix per symbol to skip most string comparisons.
    #[divan::bench]
    fn sort_symbols_by_prefix_key(b: Bencher) {
        let keyed: Vec<(u64, Expr)> = (0..N)
            .map(|i| {
                let e = sym(&format!("s{}", (i * 7919) % N));
                let name = e.as_symbol().unwrap().name();
                let mut key = [0u8; 8];
                let short = name.short().as_bytes();
                let n = short.len().min(8);
                key[..n].copy_from_slice(&short[..n]);
                (u64::from_be_bytes(key), e)
            })
            .collect();
        b.with_inputs(|| keyed.clone())
            .bench_local_refs(|v| v.sort_by_key(|(k, _)| *k));
    }
}
