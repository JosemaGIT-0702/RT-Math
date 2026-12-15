// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Assignments: `Set`, `SetDelayed`, `Unset`, `Clear` and `ClearAll`, and
//! the session's limits, which are assigned as variables (RFC 0007,
//! "Definitions").
//!
//! As in Mathematica, an assignment evaluates its right side (`Set`), then
//! the head and the arguments of its left side, unless the head holds
//! them; the left side is sorted for an `Orderless` head, and no rule is
//! applied to it. `lhs := rhs /; test` is the definition `lhs /; test :=
//! rhs`: the same left side, in the same place of the order. Sub-values,
//! up-values, assignments to lists, message texts and `Default` come with
//! step 6c.

use rtm_core::Attribute::{HoldAll, HoldFirst, Locked, Protected, ReadProtected, SequenceHold};
use rtm_core::{Attributes, Expr, ExprKind, SymbolId, system};

use super::{Builtin, MessageText, Outcome, Value, error};
use crate::definitions::{Place, Rule};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count, count, pattern_failure};
use crate::session::Settings;

const SETRAW: &[MessageText] = &[error("setraw", "Cannot assign to raw object `1`.")];

const SSYM: &[MessageText] = &[error(
    "ssym",
    "`1` is not a symbol or a valid string pattern.",
)];

const LIMSET: &[MessageText] = &[error(
    "limset",
    "Cannot set `1` to `2`; value must be Infinity or an integer at least `3`.",
)];

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Set,
        attributes: &[HoldFirst, Protected, SequenceHold],
        messages: SETRAW,
        function: Some(set),
        value: None,
    },
    Builtin {
        symbol: system::SetDelayed,
        attributes: &[HoldAll, Protected, SequenceHold],
        messages: SETRAW,
        function: Some(set_delayed),
        value: None,
    },
    Builtin {
        symbol: system::Unset,
        attributes: &[HoldFirst, Protected, ReadProtected],
        messages: &[error("norep", "Assignment on `2` for `1` not found.")],
        function: Some(unset),
        value: None,
    },
    Builtin {
        symbol: system::Clear,
        attributes: &[HoldAll, Protected],
        messages: SSYM,
        function: Some(clear),
        value: None,
    },
    Builtin {
        symbol: system::ClearAll,
        attributes: &[HoldAll, Protected],
        messages: SSYM,
        function: Some(clear_all),
        value: None,
    },
    limit(system::DollarRecursionLimit, |ev| {
        Limit::Recursion.value(&ev.session.settings)
    }),
    limit(system::DollarIterationLimit, |ev| {
        Limit::Iteration.value(&ev.session.settings)
    }),
    limit(system::DollarMatchStepLimit, |ev| {
        Limit::MatchSteps.value(&ev.session.settings)
    }),
];

/// A limit of the session, as a variable. Its attributes are
/// Mathematica's: none.
const fn limit(symbol: SymbolId, value: Value) -> Builtin {
    Builtin {
        symbol,
        attributes: &[],
        messages: LIMSET,
        function: None,
        value: Some(value),
    }
}

/// `lhs = rhs`: evaluates `rhs`, makes it the value of `lhs`, and gives
/// it.
fn set(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [lhs, rhs] = e.args() else {
        return Ok(argument_count(system::Set, e.args().len(), 2).into());
    };
    let value = ev.evaluate_nested(rhs)?;
    Ok(match assign(ev, system::Set, lhs, &value, false)? {
        Ok(()) => Outcome::Value(value),
        Err(failure) => failure.into(),
    })
}

/// `lhs := rhs`: makes `rhs`, unevaluated, the value of `lhs`.
fn set_delayed(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [lhs, rhs] = e.args() else {
        return Ok(argument_count(system::SetDelayed, e.args().len(), 2).into());
    };
    Ok(match assign(ev, system::SetDelayed, lhs, rhs, true)? {
        Ok(()) => null(),
        Err(failure) => failure.into(),
    })
}

/// Makes `rhs` the value of `lhs`, for the assignment `f`.
fn assign(
    ev: &mut Evaluator<'_>,
    f: SymbolId,
    lhs: &Expr,
    rhs: &Expr,
    delayed: bool,
) -> eval::Result<Result<(), Failure>> {
    let (lhs, target) = match target(ev, f, lhs)? {
        Ok(found) => found,
        Err(failure) => return Ok(Err(failure)),
    };
    let (id, place) = match target {
        Target::Limit(limit) => {
            let value = if delayed {
                ev.evaluate_nested(rhs)?
            } else {
                rhs.clone()
            };
            return Ok(limit.set(&mut ev.session.settings, &value));
        }
        Target::Rules(id, place) => (id, place),
    };
    // A condition on the right side is one on the left.
    let (lhs, rhs) = match (delayed, rhs.has_head(system::Condition), rhs.args()) {
        (true, true, [value, test]) => {
            (Expr::normal(system::Condition, [lhs, test.clone()]), value)
        }
        _ => (lhs, rhs),
    };
    let rule = match Rule::new(&lhs, rhs) {
        Ok(rule) => rule,
        Err(error) => return Ok(Err(pattern_failure(&error))),
    };
    ev.session.define(id, place, rule);
    Ok(Ok(()))
}

/// `lhs =.`: removes the definition of `lhs`. A symbol without a value is
/// left as it is, silently, as in Mathematica; a call without one is an
/// error.
fn unset(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let [lhs] = e.args() else {
        return Ok(argument_count(system::Unset, e.args().len(), 1).into());
    };
    let (lhs, target) = match target(ev, system::Unset, lhs)? {
        Ok(found) => found,
        Err(failure) => return Ok(failure.into()),
    };
    match target {
        Target::Limit(limit) => limit.reset(&mut ev.session.settings),
        Target::Rules(id, place) => {
            if !ev.session.undefine(id, place, &lhs) && place == Place::Down {
                let failure = Failure::new(system::Unset, "norep", [lhs, Expr::symbol(id)]);
                return Ok(failure.into());
            }
        }
    }
    Ok(null())
}

/// Where an assignment to a left side goes.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// A session limit.
    Limit(Limit),
    /// The rules of a symbol.
    Rules(SymbolId, Place),
}

/// The left side `lhs` of the assignment `f`, as it is stored, and where
/// it goes; a failure when it cannot be assigned to.
fn target(
    ev: &mut Evaluator<'_>,
    f: SymbolId,
    lhs: &Expr,
) -> eval::Result<Result<(Expr, Target), Failure>> {
    // Inside a condition or `HoldPattern` nothing is evaluated.
    let (core, wrapped) = unwrapped(lhs);
    let lhs = if wrapped { lhs.clone() } else { ev.lhs(lhs)? };
    let core = if wrapped { core.clone() } else { lhs.clone() };
    let (id, place) = match core.kind() {
        ExprKind::Symbol(id) => match Limit::of(id) {
            Some(limit) if !wrapped => return Ok(Ok((lhs, Target::Limit(limit)))),
            _ => (id, Place::Own),
        },
        ExprKind::Normal { head, .. } => match head.as_symbol() {
            // Lists, message texts and `Default` (step 6c).
            Some(system::List | system::MessageName | system::Default) => {
                return Ok(Err(not_yet(&lhs)));
            }
            Some(id) => (id, Place::Down),
            // Sub-values (step 6c).
            None if !head.is_atom() => return Ok(Err(not_yet(&lhs))),
            None => return Ok(Err(Failure::new(f, "setraw", [head.clone()]))),
        },
        _ => return Ok(Err(Failure::new(f, "setraw", [core.clone()]))),
    };
    if ev.session.symbols.attributes(id).contains(Protected) {
        let failure = match place {
            Place::Own => Failure::new(f, "wrsym", [Expr::symbol(id)]),
            Place::Down => Failure::new(f, "write", [Expr::symbol(id), lhs]),
        };
        return Ok(Err(failure));
    }
    Ok(Ok((lhs, Target::Rules(id, place))))
}

/// The left side `e` without the conditions and `HoldPattern` around it,
/// and whether it had any.
fn unwrapped(mut e: &Expr) -> (&Expr, bool) {
    let mut wrapped = false;
    loop {
        e = match e.args() {
            [x, _] if e.has_head(system::Condition) => x,
            [x] if e.has_head(system::HoldPattern) => x,
            _ => return (e, wrapped),
        };
        wrapped = true;
    }
}

/// The failure for an assignment step 6c brings.
fn not_yet(lhs: &Expr) -> Failure {
    Failure::new(system::General, "unavail", [lhs.clone()])
}

/// `Clear[s, …]`: removes the values and definitions of the symbols `s`,
/// given as symbols, names or name patterns (`"Global`*"`), keeping their
/// attributes.
fn clear(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    clear_symbols(ev, e, system::Clear)
}

/// `ClearAll[s, …]`: as `Clear`, and removes their attributes too.
fn clear_all(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    clear_symbols(ev, e, system::ClearAll)
}

/// `Clear` or `ClearAll`, as `f` says. Everything is checked before
/// anything changes.
fn clear_symbols(ev: &mut Evaluator<'_>, e: &Expr, f: SymbolId) -> eval::Result<Outcome> {
    let all = f == system::ClearAll;
    let mut ids = Vec::new();
    for arg in e.args() {
        match arg.kind() {
            ExprKind::Symbol(id) => ids.push(id),
            ExprKind::String(pattern) => ids.extend(names(ev, pattern)),
            _ => return Ok(Failure::new(f, "ssym", [arg.clone()]).into()),
        }
    }
    for &id in &ids {
        if Limit::of(id).is_some() {
            continue;
        }
        let attributes = ev.session.symbols.attributes(id);
        if attributes.contains(Protected) {
            return Ok(Failure::new(f, "wrsym", [Expr::symbol(id)]).into());
        }
        if all && attributes.contains(Locked) {
            return Ok(Failure::new(f, "locked", [Expr::symbol(id)]).into());
        }
    }
    for id in ids {
        if let Some(limit) = Limit::of(id) {
            limit.reset(&mut ev.session.settings);
            continue;
        }
        ev.session.clear(id);
        if all {
            ev.session.set_attributes(id, Attributes::EMPTY);
        }
    }
    Ok(null())
}

/// The symbols a name or name pattern stands for: a name is resolved in
/// the session's contexts; in a pattern, `*` stands for any characters and
/// `@` for one or more that are not uppercase letters, neither crossing a
/// context mark. A pattern without a context matches the symbols of
/// `$Context` and `$ContextPath` by their short names.
fn names(ev: &Evaluator<'_>, pattern: &str) -> Vec<SymbolId> {
    let contexts = &ev.session.contexts;
    if !pattern.contains(['*', '@']) {
        return contexts.resolve(pattern).into_iter().collect();
    }
    let qualified = pattern.contains('`');
    SymbolId::all()
        .filter(|id| {
            let name = id.name();
            if qualified {
                glob(pattern.as_bytes(), name.as_str().as_bytes())
            } else {
                let context = name.context();
                (contexts.context() == context || contexts.path().any(|c| c == context))
                    && glob(pattern.as_bytes(), name.short().as_bytes())
            }
        })
        .collect()
}

/// Whether the name `s` matches the name pattern `p` (see [`names`]).
fn glob(p: &[u8], s: &[u8]) -> bool {
    match p.split_first() {
        None => s.is_empty(),
        Some((b'*', rest)) => (0..=s.len())
            .take_while(|&n| n == 0 || s[n - 1] != b'`')
            .any(|n| glob(rest, &s[n..])),
        Some((b'@', rest)) => (1..=s.len())
            .take_while(|&n| s[n - 1] != b'`' && !s[n - 1].is_ascii_uppercase())
            .any(|n| glob(rest, &s[n..])),
        Some((c, rest)) => s.first() == Some(c) && glob(rest, &s[1..]),
    }
}

/// A limit of the session, assigned as a variable: `$RecursionLimit = 20`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Limit {
    Recursion,
    Iteration,
    MatchSteps,
}

impl Limit {
    /// The limit `id` names, if it names one.
    fn of(id: SymbolId) -> Option<Limit> {
        Some(match id {
            system::DollarRecursionLimit => Limit::Recursion,
            system::DollarIterationLimit => Limit::Iteration,
            system::DollarMatchStepLimit => Limit::MatchSteps,
            _ => return None,
        })
    }

    fn symbol(self) -> SymbolId {
        match self {
            Limit::Recursion => system::DollarRecursionLimit,
            Limit::Iteration => system::DollarIterationLimit,
            Limit::MatchSteps => system::DollarMatchStepLimit,
        }
    }

    /// The smallest value allowed: Mathematica's 20 for its limits, 1 for
    /// RT-Math's `$MatchStepLimit`.
    fn min(self) -> u64 {
        match self {
            Limit::Recursion | Limit::Iteration => 20,
            Limit::MatchSteps => 1,
        }
    }

    /// Its value in `settings`; `u64::MAX` for no limit.
    fn get(self, settings: &Settings) -> u64 {
        let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        match self {
            Limit::Recursion => wide(settings.recursion_limit),
            Limit::Iteration => wide(settings.iteration_limit),
            Limit::MatchSteps => settings.match_step_limit,
        }
    }

    fn put(self, settings: &mut Settings, n: u64) {
        let narrow = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        match self {
            Limit::Recursion => settings.recursion_limit = narrow(n),
            Limit::Iteration => settings.iteration_limit = narrow(n),
            Limit::MatchSteps => settings.match_step_limit = n,
        }
    }

    /// Its value as an expression: the number, or `Infinity`.
    fn value(self, settings: &Settings) -> Expr {
        match self.get(settings) {
            u64::MAX => Expr::symbol(system::Infinity),
            n => Expr::number(rtm_num::Integer::from(n)),
        }
    }

    /// Sets it to `value`, an integer at least [`min`](Self::min) or
    /// `Infinity`.
    fn set(self, settings: &mut Settings, value: &Expr) -> Result<(), Failure> {
        let infinite = value.is_symbol(system::Infinity)
            || (value.has_head(system::DirectedInfinity) && value.args() == [Expr::from(1)]);
        let n = if infinite {
            Some(u64::MAX)
        } else {
            value
                .as_number()
                .and_then(|n| n.as_integer())
                .and_then(|n| n.to_u64())
                .filter(|&n| n >= self.min())
        };
        match n {
            Some(n) => {
                self.put(settings, n);
                Ok(())
            }
            None => {
                let symbol = self.symbol();
                let params = [
                    Expr::symbol(symbol),
                    value.clone(),
                    count(self.min() as usize),
                ];
                Err(Failure::new(symbol, "limset", params))
            }
        }
    }

    /// Sets it back to its default.
    fn reset(self, settings: &mut Settings) {
        self.put(settings, self.get(&Settings::default()));
    }
}

fn null() -> Outcome {
    Outcome::Value(Expr::symbol(system::Null))
}

#[cfg(test)]
mod tests;
