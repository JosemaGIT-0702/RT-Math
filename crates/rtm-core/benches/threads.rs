// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks where threads share data, run without the allocation
//! profiler (its bookkeeping would add contention of its own): whether each
//! symbol should have one shared node, interning under contention, and what
//! `Arc` costs over `Rc` (RFC 0001, Q1).

use std::hint::black_box;
use std::rc::Rc;
use std::sync::Arc;

use divan::Bencher;
use rtm_core::{Expr, SymbolId, system};

fn main() {
    divan::main();
}

/// Clones made per timed iteration, so each sample is far above the
/// timer's resolution.
const CLONES: usize = 1000;

/// `Expr::symbol` as it is: a new node per use (allocate and free).
#[divan::bench(threads = [1, 4, 8])]
fn symbol_new_node(b: Bencher) {
    b.bench(|| {
        for _ in 0..CLONES {
            drop(black_box(Expr::symbol(black_box(system::Plus))));
        }
    });
}

/// Prototype: one shared node per symbol, cloned per use. All threads
/// clone `Plus`, so they contend on one reference count.
#[divan::bench(threads = [1, 4, 8])]
fn symbol_shared_node(b: Bencher) {
    let plus = Expr::symbol(system::Plus);
    b.bench(|| {
        for _ in 0..CLONES {
            drop(black_box(black_box(&plus).clone()));
        }
    });
}

/// Interning a name that exists: a read lock and a hash lookup.
#[divan::bench(threads = [1, 4, 8])]
fn intern_existing(b: Bencher) {
    SymbolId::intern("Bench`x").unwrap();
    b.bench(|| {
        for _ in 0..CLONES {
            black_box(SymbolId::intern(black_box("Bench`x")).unwrap());
        }
    });
}

/// Clone and drop through `Arc` (atomic count), as `Expr` does...
#[divan::bench]
fn clone_drop_arc(b: Bencher) {
    let a = Arc::new(0u64);
    b.bench_local(|| {
        for _ in 0..CLONES {
            drop(black_box(Arc::clone(black_box(&a))));
        }
    });
}

/// ...and through `Rc` (plain count), the alternative RFC 0001 rejected.
#[divan::bench]
fn clone_drop_rc(b: Bencher) {
    let a = Rc::new(0u64);
    b.bench_local(|| {
        for _ in 0..CLONES {
            drop(black_box(Rc::clone(black_box(&a))));
        }
    });
}
