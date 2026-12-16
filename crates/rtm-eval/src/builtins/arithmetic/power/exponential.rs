// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The exact powers of `E` (checked against Mathematica 15):
//!
//! - `E^Log[w]` is `w`, and a product with one `Log` raises its argument:
//!   `E^(x Log[y])` is `y^x`, `E^(Log[x]/Log[y])` is `x^(1/Log[y])`;
//! - in a sum, the terms `Log[w]` and `c Log[w]` for a number `c` come
//!   out: `E^(2 Log[x] + y)` is `E^y x^2`, `E^(Log[2] + Log[3])` is 6;
//!   others stay, `E^(x Log[y] + z)`;
//! - a numeric exponent with a multiple of `I Pi/2` takes it out as a
//!   unit: `E^(I Pi)` is -1, `E^(3 I Pi/2)` is `-I`, `E^(I Pi + 1)` is
//!   `-E`, `E^((1 + I) Pi)` is `-E^Pi`; `E^(I Pi/3)` and `E^(I Pi + x)`
//!   stay.

use rtm_core::{Expr, system};
use rtm_num::Number;

use crate::builtins::numeric::is_numeric;
use crate::eval::{self, Evaluator};

/// The value of `E^x`, if one of the rules gives one.
pub(super) fn power_of_e(ev: &mut Evaluator<'_>, x: &Expr) -> eval::Result<Option<Expr>> {
    if let Some(w) = log_argument(x) {
        return Ok(Some(w.clone()));
    }
    if x.has_head(system::Times)
        && let Some(value) = log_product(x)
    {
        return Ok(Some(value));
    }
    if x.has_head(system::Plus)
        && let Some(value) = log_terms(x)
    {
        return Ok(Some(value));
    }
    if is_numeric(ev, x)? {
        return Ok(unit_part(x));
    }
    Ok(None)
}

/// `w` when `x` is `Log[w]`.
fn log_argument(x: &Expr) -> Option<&Expr> {
    match x.args() {
        [w] if x.has_head(system::Log) => Some(w),
        _ => None,
    }
}

/// `E^(c Log[w])` as `w^c`, for a product with one `Log` factor.
fn log_product(x: &Expr) -> Option<Expr> {
    let args = x.args();
    let mut logs = args
        .iter()
        .enumerate()
        .filter(|(_, a)| log_argument(a).is_some());
    let (i, log) = logs.next()?;
    if logs.next().is_some() {
        return None;
    }
    let mut rest: Vec<Expr> = args[..i].iter().chain(&args[i + 1..]).cloned().collect();
    let exponent = match rest.len() {
        1 => rest.pop().expect("one factor"),
        _ => Expr::normal(system::Times, rest),
    };
    let w = log_argument(log).expect("a Log").clone();
    Some(Expr::normal(system::Power, [w, exponent]))
}

/// `E^(Log[w] + c Log[v] + rest)` as `w v^c E^rest`, for a number `c`.
fn log_terms(x: &Expr) -> Option<Expr> {
    let mut factors: Vec<Expr> = Vec::new();
    let mut rest: Vec<Expr> = Vec::new();
    for t in x.args() {
        if let Some(w) = log_argument(t) {
            factors.push(w.clone());
            continue;
        }
        if let [c, log] = t.args()
            && t.has_head(system::Times)
            && c.as_number().is_some()
            && let Some(w) = log_argument(log)
        {
            factors.push(Expr::normal(system::Power, [w.clone(), c.clone()]));
            continue;
        }
        rest.push(t.clone());
    }
    if factors.is_empty() {
        return None;
    }
    if !rest.is_empty() {
        factors.push(Expr::normal(
            system::Power,
            [Expr::symbol(system::E), sum(rest)],
        ));
    }
    Some(Expr::normal(system::Times, factors))
}

/// `E^(r I Pi + rest)` as `I^(2 r) E^rest` for a numeric exponent and a
/// rational `r` that is a multiple of 1/2. The term is `c Pi` for an
/// exact complex `c`, whose real part stays: `E^((1 + I) Pi)` is
/// `-E^Pi`.
fn unit_part(x: &Expr) -> Option<Expr> {
    let terms: &[Expr] = if x.has_head(system::Plus) {
        x.args()
    } else {
        core::slice::from_ref(x)
    };
    for (i, t) in terms.iter().enumerate() {
        let [c, pi] = t.args() else {
            continue;
        };
        if !(t.has_head(system::Times) && pi.as_symbol() == Some(system::Pi)) {
            continue;
        }
        let Some(c) = c.as_number().filter(|c| c.is_exact() && c.is_complex()) else {
            continue;
        };
        let Some(quarter_turns) = c
            .im()
            .checked_mul(&Number::from(2))
            .ok()
            .and_then(|n| n.as_integer().and_then(|n| n.to_i64()))
        else {
            continue;
        };
        let unit = match quarter_turns.rem_euclid(4) {
            0 => Number::ONE,
            1 => Number::i(),
            2 => Number::MINUS_ONE,
            _ => -Number::i(),
        };
        let mut rest: Vec<Expr> = terms[..i].iter().chain(&terms[i + 1..]).cloned().collect();
        let re = c.re();
        if !re.is_zero() {
            rest.push(Expr::normal(
                system::Times,
                [Expr::number(re), Expr::symbol(system::Pi)],
            ));
        }
        if rest.is_empty() {
            return Some(Expr::number(unit));
        }
        let power = Expr::normal(system::Power, [Expr::symbol(system::E), sum(rest)]);
        return Some(Expr::normal(system::Times, [Expr::number(unit), power]));
    }
    None
}

fn sum(mut terms: Vec<Expr>) -> Expr {
    match terms.len() {
        1 => terms.pop().expect("one term"),
        _ => Expr::normal(system::Plus, terms),
    }
}
