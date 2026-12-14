// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers shared by the tests.

use proptest::prelude::*;
use rtm_num::{Number, Rational};

use crate::{Expr, SymbolId, system};

/// The symbol ``ExprTest`short``.
pub(crate) fn sym(short: &str) -> Expr {
    Expr::symbol(SymbolId::intern(&format!("ExprTest`{short}")).unwrap())
}

/// A number from a literal, or a rational from `p/q`.
pub(crate) fn num(text: &str) -> Expr {
    match text.split_once('/') {
        Some((p, q)) => Expr::from(Rational::new(p.parse().unwrap(), q.parse().unwrap()).unwrap()),
        None => Expr::number(text.parse::<Number>().unwrap()),
    }
}

/// `head[args...]`.
pub(crate) fn f(head: &Expr, args: &[Expr]) -> Expr {
    Expr::normal(head.clone(), args.iter().cloned())
}

/// Random expressions over a small set of leaves, so that equal
/// subexpressions built separately come up often, with associations among
/// them. Every leaf prints differently in `Debug`, so the `FullForm` text
/// identifies the structure: no leaf is the symbol `Association`, so an
/// association never prints like a normal expression.
pub(crate) fn any_expr() -> impl Strategy<Value = Expr> {
    let leaf = prop_oneof![
        prop::sample::select(vec!["x", "y", "f", "g"]).prop_map(sym),
        (-3i64..3).prop_map(Expr::from),
        prop::sample::select(vec!["1/2", "-1/3", "1.", "0.5", "1.`30"]).prop_map(num),
        prop::sample::select(vec!["", "x", "a b"]).prop_map(Expr::string),
    ];
    leaf.prop_recursive(5, 64, 4, |inner| {
        prop_oneof![
            4 => (inner.clone(), prop::collection::vec(inner.clone(), 0..4))
                .prop_map(|(head, args)| Expr::normal(head, args)),
            1 => prop::collection::vec((inner.clone(), inner, any::<bool>()), 0..12)
                .prop_map(|rules| {
                    let rules = rules.into_iter().map(|(key, value, delayed)| {
                        let head = if delayed { system::RuleDelayed } else { system::Rule };
                        Expr::normal(head, [key, value])
                    });
                    Expr::association(rules).unwrap()
                }),
        ]
    })
}
