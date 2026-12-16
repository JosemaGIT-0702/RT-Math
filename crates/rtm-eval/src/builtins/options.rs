// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Options of built-ins: `name -> value` arguments after the others.

use rtm_core::{Expr, SymbolId, system};

use crate::failure::{Failure, count};

/// The options `given` to the call `call` of `f`, its arguments after
/// position `after`: each `name -> value` (or `:>`, or a list of them)
/// with `name` among `names`. Gives their values in the order of `names`,
/// `None` for those not given; as in Mathematica, the first given wins.
pub(super) fn options<const N: usize>(
    f: SymbolId,
    call: &Expr,
    given: &[Expr],
    after: usize,
    names: [SymbolId; N],
) -> Result<[Option<Expr>; N], Failure> {
    let mut values = [const { None }; N];
    let mut rules = Vec::new();
    for option in given {
        if option.has_head(system::List) {
            rules.extend(option.args());
        } else {
            rules.push(option);
        }
        let all_rules = rules.iter().all(|r| is_rule(r));
        if !all_rules || !(is_rule(option) || option.has_head(system::List)) {
            let params = [option.clone(), count(after), call.clone()];
            return Err(Failure::new(f, "nonopt", params));
        }
    }
    for rule in rules {
        let [name, value] = rule.args() else {
            unreachable!("a rule")
        };
        let i = name
            .as_symbol()
            .and_then(|id| names.iter().position(|&n| n == id));
        match i {
            Some(i) => {
                values[i].get_or_insert_with(|| value.clone());
            }
            None => return Err(Failure::new(f, "optx", [name.clone(), call.clone()])),
        }
    }
    Ok(values)
}

/// Whether `e` is written as an option, `name -> value`, rather than as a
/// positional argument such as a level specification.
pub(super) fn is_option(e: &Expr) -> bool {
    is_rule(e) && e.args()[0].as_symbol().is_some()
}

/// A non-negative integer, or `Infinity` (`u64::MAX`): a count limit.
pub(super) fn limit(e: &Expr) -> Option<u64> {
    if crate::levels::is_infinity(e) {
        return Some(u64::MAX);
    }
    e.as_number()?.as_integer()?.to_u64()
}

fn is_rule(e: &Expr) -> bool {
    (e.has_head(system::Rule) || e.has_head(system::RuleDelayed)) && e.args().len() == 2
}
