// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers for the crate's tests.

use rtm_core::{Expr, ExprKind, system};

use crate::kernel::{Event, Input, Kernel};

/// What an input gave, printed: the values of its statements, briefly
/// (see [`brief`]), and its messages.
#[derive(Debug, Default)]
pub(crate) struct Run {
    pub(crate) values: Vec<String>,
    pub(crate) messages: Vec<String>,
}

/// Evaluates `input` and prints what it gave. Syntax errors panic.
pub(crate) fn run(kernel: &Kernel, input: impl Into<Input>) -> Run {
    let mut run = Run::default();
    for event in kernel.evaluate(input) {
        match event {
            Event::Result(e) => run.values.push(kernel.input_form(&brief(&e))),
            Event::Message(m) => run.messages.push(m.to_string()),
            other => panic!("{other:?}"),
        }
    }
    run
}

/// A kernel after the inputs `setup`, which must issue no messages.
pub(crate) fn kernel(setup: &[&str]) -> Kernel {
    let kernel = Kernel::start().expect("a kernel");
    for input in setup {
        let run = run(&kernel, *input);
        assert!(run.messages.is_empty(), "{input}: {:?}", run.messages);
    }
    kernel
}

/// The value of `input`, a single statement, printed briefly.
pub(crate) fn value(kernel: &Kernel, input: &str) -> String {
    let mut values = run(kernel, input).values;
    assert_eq!(values.len(), 1, "{input}: {values:?}");
    values.remove(0)
}

/// The messages of `input`.
pub(crate) fn messages(kernel: &Kernel, input: &str) -> Vec<String> {
    run(kernel, input).messages
}

/// `e` with its failures' and warnings' `"Location"` and `"Expression"`
/// left out, so that tests of values compare what failed, not where.
pub(crate) fn brief(e: &Expr) -> Expr {
    if let Some(association) = e.as_association() {
        let rules = association.rules().iter().map(brief);
        return Expr::association(rules).expect("rules");
    }
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    if let [tag, details] = args
        && (e.has_head(system::Failure) || e.has_head(system::Warning))
        && let Some(association) = details.as_association()
    {
        let kept = association
            .rules()
            .iter()
            .filter(|r| !matches!(r.args()[0].as_str(), Some("Location" | "Expression")))
            .map(brief);
        let details = Expr::association(kept).expect("rules");
        return Expr::normal(head.clone(), [tag.clone(), details]);
    }
    Expr::normal(brief(head), args.iter().map(brief))
}

/// A failure's printed form, briefly, for `f::tag` with these parameters.
pub(crate) fn failure(f: &str, tag: &str, params: &str) -> String {
    format!(
        "Failure[\"{tag}\", <|\"MessageTemplate\" :> {f}::{tag}, \"MessageParameters\" -> {{{params}}}|>]"
    )
}
