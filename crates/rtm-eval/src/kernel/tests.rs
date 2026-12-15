// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::thread;

use rtm_core::{Expr, SymbolId};

use super::*;

/// The events of `input`, printed.
fn events(kernel: &Kernel, input: impl Into<Input>) -> Vec<String> {
    kernel
        .evaluate(input)
        .map(|event| match event {
            Event::Result(e) => kernel.input_form(&e),
            Event::SyntaxError(error) => format!("syntax error: {error}"),
            Event::Message(message) => format!("message: {message}"),
        })
        .collect()
}

#[test]
fn statements_are_evaluated_in_order() {
    let kernel = Kernel::start().unwrap();
    assert_eq!(events(&kernel, "f[x]\n{1, 2}"), ["f[x]", "{1, 2}"]);
    assert_eq!(events(&kernel, ""), Vec::<String>::new());
    let f = Expr::symbol(SymbolId::intern("Global`f").unwrap());
    assert_eq!(events(&kernel, Expr::normal(f, [Expr::from(1)])), ["f[1]"]);
}

#[test]
fn syntax_errors_end_the_input() {
    let kernel = Kernel::start().unwrap();
    let got = events(&kernel, "a\nf[\n");
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], "a");
    assert!(got[1].starts_with("syntax error"), "{got:?}");
}

#[test]
fn inputs_queue_and_events_wait() {
    let kernel = Kernel::start().unwrap();
    // Several inputs given before any event is read.
    let evaluations: Vec<Evaluation> = (0..10)
        .map(|i| kernel.evaluate(format!("g[{i}]")))
        .collect();
    for (i, evaluation) in evaluations.into_iter().enumerate().rev() {
        let got: Vec<_> = evaluation.collect();
        assert_eq!(got.len(), 1);
        let Event::Result(e) = &got[0] else { panic!() };
        assert_eq!(kernel.input_form(e), format!("g[{i}]"));
    }
    // An evaluation nobody reads does not block the next.
    drop(kernel.evaluate("a"));
    assert_eq!(events(&kernel, "b"), ["b"]);
}

#[test]
fn kernels_are_independent_and_shareable() {
    let kernel = Kernel::start().unwrap();
    thread::scope(|s| {
        for i in 0..4 {
            let kernel = &kernel;
            s.spawn(move || assert_eq!(events(kernel, format!("h[{i}]")), [format!("h[{i}]")]));
        }
    });
    let others: Vec<Kernel> = (0..4).map(|_| Kernel::start().unwrap()).collect();
    for k in &others {
        assert_eq!(events(k, "x"), ["x"]);
    }
    // Dropping waits for the threads.
    drop(others);
}

#[test]
fn aborts_start_down() {
    let kernel = Kernel::start().unwrap();
    let handle = kernel.abort_handle();
    handle.abort();
    // Asked between inputs: the next input starts with the flag down.
    assert_eq!(events(&kernel, "a"), ["a"]);
    assert!(!handle.is_set());
}
