// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rtm_core::{Expr, SymbolId, system};
use rtm_pattern::Pattern;

use super::super::{Evaluator, Result};
use crate::builtins::Outcome;
use crate::definitions::{Rule, Rules};
use crate::kernel::Kernel;
use crate::testing::{failure, run};

fn truth(b: bool) -> Expr {
    Expr::symbol(if b { system::True } else { system::False })
}

/// `testInt[x]`: whether `x` is an integer.
pub(crate) fn test_int(_: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    let int = e.args()[0]
        .as_number()
        .is_some_and(|n| n.as_integer().is_some());
    Ok(Outcome::Value(truth(int)))
}

/// `testMatchQ[e, p]`: whether `p` matches `e`.
pub(crate) fn test_match_q(ev: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    let [x, p] = e.args() else { panic!("{e:?}") };
    let p = Pattern::new(p).unwrap();
    Ok(Outcome::Value(truth(ev.matches(&p, x)?)))
}

/// `testRules[e, {lhs :> rhs, …}]`: the result of the first of the rules,
/// entered in this order, that applies to `e`; `noRule` if none does.
pub(crate) fn test_rules(ev: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    let [x, list] = e.args() else { panic!("{e:?}") };
    let mut rules = Rules::default();
    for r in list.args() {
        let [lhs, rhs] = r.args() else {
            panic!("{r:?}")
        };
        rules
            .insert(Rule::new(lhs, rhs, &|| true).unwrap(), &|| true)
            .unwrap();
    }
    let value = ev.apply_rules(&rules, x)?;
    let none = || Expr::symbol(SymbolId::intern("Global`noRule").unwrap());
    Ok(Outcome::Value(value.unwrap_or_else(none)))
}

/// `testSteps[n]`: sets `$MatchStepLimit` to `n`.
pub(crate) fn test_steps(ev: &mut Evaluator<'_>, e: &Expr) -> Result<Outcome> {
    let n = e.args()[0].as_number().unwrap().as_integer().unwrap();
    ev.session.settings.match_step_limit = n.to_u64().unwrap();
    Ok(Outcome::Value(Expr::symbol(system::Null)))
}

fn value(kernel: &Kernel, input: &str) -> String {
    let mut values = run(kernel, input).values;
    assert_eq!(values.len(), 1, "{input}: {values:?}");
    values.remove(0)
}

#[test]
fn conditions_and_tests_are_evaluated() {
    let kernel = Kernel::start().unwrap();
    assert_eq!(value(&kernel, "testMatchQ[5, x_ /; testInt[x]]"), "True");
    assert_eq!(value(&kernel, "testMatchQ[a, x_ /; testInt[x]]"), "False");
    assert_eq!(value(&kernel, "testMatchQ[{1, 2}, {__?testInt}]"), "True");
    assert_eq!(value(&kernel, "testMatchQ[{1, a}, {__?testInt}]"), "False");
    // Only True is true.
    assert_eq!(value(&kernel, "testMatchQ[1, x_ /; maybe]"), "False");
    // A condition is tried on each match until one holds.
    assert_eq!(
        value(
            &kernel,
            "testRules[f[a, 1, b], {f[x___, y_ /; testInt[y], z___] :> {x, z}}]"
        ),
        "{a, b}"
    );
}

#[test]
fn rules_apply_in_order() {
    let kernel = Kernel::start().unwrap();
    let rules = "{g[x_] :> a[x], g[x_Integer] :> b[x], g[3] :> c, g[x_, y_] :> h[y, x]}";
    for (e, expected) in [
        ("g[3]", "c"),
        ("g[4]", "b[4]"),
        ("g[q]", "a[q]"),
        ("g[1, 2]", "h[2, 1]"),
        ("g[]", "noRule"),
    ] {
        let input = format!("testRules[{e}, {rules}]");
        assert_eq!(value(&kernel, &input), expected, "{e}");
    }
}

#[test]
fn stops_in_conditions_stop_the_statement() {
    let kernel = Kernel::start().unwrap();
    assert_eq!(
        value(&kernel, "testMatchQ[1, x_ /; testDown[5000]]"),
        failure("$IterationLimit", "itlim", "4096")
    );
}

#[test]
fn match_step_limit() {
    let kernel = Kernel::start().unwrap();
    let ones = vec!["1"; 30].join(", ");
    let input = format!("testMatchQ[f[{ones}], f[x__, y__, z__] /; False]");
    assert_eq!(value(&kernel, &input), "False");
    let got = run(&kernel, format!("testSteps[1000]; {input}"));
    assert_eq!(got.values, [failure("$MatchStepLimit", "mslim", "1000")]);
    assert_eq!(
        got.messages,
        ["$MatchStepLimit::mslim: Match step limit of 1000 exceeded."]
    );
}
