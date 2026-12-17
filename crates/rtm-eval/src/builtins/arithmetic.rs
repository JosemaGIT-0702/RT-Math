// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arithmetic: `Plus`, `Times`, `Minus`, `Subtract`, `Divide`, and the
//! infinities (RFC 0007, "Numbers and arithmetic").
//!
//! The arguments of `Plus` and `Times` arrive evaluated, flattened and
//! sorted in the canonical order, numbers first. Each function then does
//! what Mathematica does automatically (checked against Mathematica 15):
//!
//! - numbers combine, exact with inexact as `rtm-num` does: `1 + 2.5` is
//!   `3.5`;
//! - like terms collect, their numeric coefficients added: `x + 2 x` is
//!   `3 x`; a coefficient that adds up to an inexact 0 leaves that 0:
//!   `y + 2. x - 2. x` is `0. + y`;
//! - like factors collect, their exponents added: `x x^a` is `x^(1 + a)`,
//!   `x / x` is 1. Powers of numbers combine with each other and with the
//!   number in front by their own rules (`products.rs`): `Sqrt[2] Sqrt[3]`
//!   is `Sqrt[6]`, `6 2^x` is `3 2^(1 + x)`;
//! - `Infinity` swallows finite terms (`Infinity + x` is `Infinity`) and
//!   takes positive factors into its direction (`2 Infinity` is
//!   `Infinity`, `I Infinity` is `DirectedInfinity[I]`), real numeric
//!   ones as their sign from their machine value (`(1 - Pi) Infinity` is
//!   `-Infinity`; see `numeric::machine_value`);
//! - a product of a sum and a rational with numerator -1, and nothing
//!   else, takes the sign into the sum: `-(a + b)` is `-a - b` and
//!   `-(a + b)/2` is `(-a - b)/2`, but `-y (a + b)`, `-2 (a + b)` and
//!   `-1. (a + b)` stay. Mathematica reads `-(a + b) y` as
//!   `Times[Times[-1, a + b], y]`, whose inner product takes the sign in;
//!   RT-Math reads it as `Times[-1, a + b, y]` (deviation 13), which keeps
//!   it.
//!
//! Undefined results are failures (RFC 0002, deviation 4):
//! `Infinity - Infinity` and `0 Infinity` give `Infinity::indet`, and the
//! values Mathematica has for them, `ComplexInfinity` and `Indeterminate`,
//! as well as `DirectedInfinity[0]`, give ``General::undef``.

use std::slice;

use rtm_core::Attribute::{
    Flat, Listable, Locked, NumericFunction, OneIdentity, Orderless, Protected, ReadProtected,
};
use rtm_core::{Expr, system};
use rtm_num::{NumError, Number};

use super::numeric::{machine_sign, numeric_arguments};
use super::{Builtin, Outcome, error};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_count};

mod power;
mod products;
#[cfg(test)]
mod tests;

/// The attributes of `Plus` and `Times`.
const SUM_OR_PRODUCT: &[rtm_core::Attribute] = &[
    Flat,
    Listable,
    NumericFunction,
    OneIdentity,
    Orderless,
    Protected,
];

pub(super) const BUILTINS: &[Builtin] = &[
    Builtin {
        symbol: system::Plus,
        attributes: SUM_OR_PRODUCT,
        messages: &[],
        function: Some(plus),
        value: None,
    },
    Builtin {
        symbol: system::Times,
        attributes: SUM_OR_PRODUCT,
        messages: &[],
        function: Some(times),
        value: None,
    },
    Builtin {
        symbol: system::Minus,
        attributes: &[Listable, NumericFunction, Protected],
        messages: &[],
        function: Some(minus),
        value: None,
    },
    Builtin {
        symbol: system::Subtract,
        attributes: &[Listable, NumericFunction, Protected],
        messages: &[],
        function: Some(subtract),
        value: None,
    },
    Builtin {
        symbol: system::Divide,
        attributes: &[Listable, NumericFunction, Protected],
        messages: &[],
        function: Some(divide),
        value: None,
    },
    Builtin {
        symbol: system::Power,
        attributes: &[Listable, NumericFunction, OneIdentity, Protected],
        messages: power::MESSAGES,
        function: Some(power::power),
        value: None,
    },
    Builtin {
        symbol: system::Sqrt,
        attributes: &[Listable, NumericFunction, Protected],
        messages: &[],
        function: Some(power::sqrt),
        value: None,
    },
    Builtin {
        symbol: system::DirectedInfinity,
        attributes: &[Listable, Protected, ReadProtected],
        messages: &[],
        function: Some(directed_infinity),
        value: None,
    },
    Builtin {
        symbol: system::I,
        attributes: &[Locked, Protected, ReadProtected],
        messages: &[],
        function: None,
        value: Some(imaginary_unit),
    },
    Builtin {
        symbol: system::Infinity,
        attributes: &[Protected, ReadProtected],
        messages: &[error("indet", "Indeterminate expression `1` encountered.")],
        function: None,
        value: Some(infinity),
    },
    Builtin {
        symbol: system::ComplexInfinity,
        attributes: &[Protected, ReadProtected],
        messages: &[],
        function: None,
        value: Some(complex_infinity),
    },
    Builtin {
        symbol: system::Indeterminate,
        attributes: &[Protected],
        messages: &[],
        function: None,
        value: Some(indeterminate),
    },
];

/// The `Failure` for `e`, a call that computed with numbers and got
/// `error`.
pub(crate) fn number_failure(error: NumError, e: &Expr) -> Failure {
    match error {
        NumError::DivisionByZero => Failure::new(system::Power, "infy", [e.clone()]),
        NumError::Overflow => Failure::new(system::General, "ovfl", []),
        NumError::Underflow => Failure::new(system::General, "unfl", []),
        // `Indeterminate`, and any later kind of undefined result.
        _ => Failure::new(system::Infinity, "indet", [e.clone()]),
    }
}

/// The `Failure` for an indeterminate `e`.
pub(super) fn indeterminate_failure(e: &Expr) -> Outcome {
    Failure::new(system::Infinity, "indet", [e.clone()]).into()
}

/// `value`, unless it is `e` itself: a function whose result is its call
/// would be evaluated again without end.
fn changed(value: Expr, e: &Expr) -> Outcome {
    if value == *e {
        Outcome::Unevaluated
    } else {
        Outcome::Value(value)
    }
}

/// `I` is the complex number `I`.
fn imaginary_unit(_: &mut Evaluator<'_>) -> Expr {
    Expr::number(Number::i())
}

/// `Infinity` is `DirectedInfinity[1]`.
fn infinity(_: &mut Evaluator<'_>) -> Expr {
    Expr::normal(system::DirectedInfinity, [Expr::number(1)])
}

/// `ComplexInfinity` has no value in RT-Math (RFC 0002, deviation 4).
fn complex_infinity(ev: &mut Evaluator<'_>) -> Expr {
    let e = Expr::symbol(system::ComplexInfinity);
    ev.fail(undefined(&e), &e)
}

/// `Indeterminate` has no value in RT-Math (RFC 0002, deviation 4).
fn indeterminate(ev: &mut Evaluator<'_>) -> Expr {
    let e = Expr::symbol(system::Indeterminate);
    ev.fail(undefined(&e), &e)
}

/// ``General::undef`` about `e`.
fn undefined(e: &Expr) -> Failure {
    Failure::new(system::General, "undef", [e.clone()])
}

/// The direction of `e` when it is `DirectedInfinity[d]`: `Some(d)`.
pub(crate) fn direction(e: &Expr) -> Option<&Expr> {
    match e.args() {
        [d] if e.has_head(system::DirectedInfinity) => Some(d),
        _ => None,
    }
}

/// Whether the term `e` is infinite: an infinity, or a product with one.
fn is_infinite(e: &Expr) -> bool {
    direction(e).is_some() || (e.has_head(system::Times) && e.args().iter().any(is_infinity))
}

fn is_infinity(e: &Expr) -> bool {
    direction(e).is_some()
}

/// `DirectedInfinity[d]`: an infinity in the direction of `d`, `d` divided
/// by its absolute value when it is a number: `DirectedInfinity[-3/2]` is
/// `-Infinity`, `DirectedInfinity[2 I]` is `DirectedInfinity[I]`.
/// `DirectedInfinity[0]` and `DirectedInfinity[]`, Mathematica's
/// `ComplexInfinity`, have no value (RFC 0002, deviation 4). A direction
/// whose absolute value is irrational is divided by its root:
/// `DirectedInfinity[1 + I]` is `DirectedInfinity[(1 + I)/Sqrt[2]]`. A
/// real numeric direction is its sign, from its machine value:
/// `DirectedInfinity[1 - Pi]` is `-Infinity`.
fn directed_infinity(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let d = match e.args() {
        [] => return Ok(undefined(e).into()),
        [d] => d,
        args => return Ok(argument_count(system::DirectedInfinity, args.len(), 1).into()),
    };
    let Some(n) = d.as_number() else {
        let unit = match machine_sign(ev, d)? {
            Some(core::cmp::Ordering::Greater) => 1,
            Some(_) => -1,
            None => return Ok(Outcome::Unevaluated),
        };
        let unit = Expr::number(unit);
        return Ok(Outcome::Value(Expr::normal(
            system::DirectedInfinity,
            [unit],
        )));
    };
    if n.is_zero() {
        return Ok(undefined(e).into());
    }
    let unit = match unit(n) {
        Ok(Some(unit)) => unit,
        Ok(None) => return Ok(irrational_unit(n, e)),
        Err(error) => return Ok(number_failure(error, e).into()),
    };
    if unit == *n && (unit.is_exact() || !n.is_complex()) {
        return Ok(Outcome::Unevaluated);
    }
    Ok(Outcome::Value(Expr::normal(
        system::DirectedInfinity,
        [Expr::number(unit)],
    )))
}

/// `DirectedInfinity[n / Sqrt[a^2 + b^2]]` for an exact `n = a + b I`
/// whose absolute value is irrational.
fn irrational_unit(n: &Number, e: &Expr) -> Outcome {
    let square = n
        .re()
        .checked_mul(&n.re())
        .and_then(|a| a.checked_add(&n.im().checked_mul(&n.im())?));
    match square {
        Ok(square) => {
            let minus_half = Number::MINUS_ONE
                .checked_div(&Number::from(2))
                .expect("-1/2");
            let root = Expr::normal(
                system::Power,
                [Expr::number(square), Expr::number(minus_half)],
            );
            let unit = Expr::normal(system::Times, [Expr::number(n.clone()), root]);
            Outcome::Value(Expr::normal(system::DirectedInfinity, [unit]))
        }
        Err(error) => number_failure(error, e).into(),
    }
}

/// `n / |n|` for a nonzero number: exactly ±1 for a real one; `None` when
/// the absolute value is irrational.
fn unit(n: &Number) -> Result<Option<Number>, NumError> {
    if !n.is_complex() {
        return Ok(Some(if n.is_negative() {
            Number::MINUS_ONE
        } else {
            Number::ONE
        }));
    }
    match n.abs()? {
        Some(r) => n.checked_div(&r).map(Some),
        None => Ok(None),
    }
}

/// `Minus[x]` is `-x`, `Times[-1, x]`.
fn minus(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [x] => Outcome::Value(Expr::normal(system::Times, [Expr::number(-1), x.clone()])),
        args => argument_count(system::Minus, args.len(), 1).into(),
    })
}

/// `Subtract[a, b]` is `a - b`, `Plus[a, Times[-1, b]]`.
fn subtract(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [a, b] => {
            let minus_b = Expr::normal(system::Times, [Expr::number(-1), b.clone()]);
            Outcome::Value(Expr::normal(system::Plus, [a.clone(), minus_b]))
        }
        args => argument_count(system::Subtract, args.len(), 2).into(),
    })
}

/// `Divide[a, b]` is `a / b`, `Times[a, Power[b, -1]]`.
fn divide(_: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    Ok(match e.args() {
        [a, b] => {
            let recip = Expr::normal(system::Power, [b.clone(), Expr::number(-1)]);
            Outcome::Value(Expr::normal(system::Times, [a.clone(), recip]))
        }
        args => argument_count(system::Divide, args.len(), 2).into(),
    })
}

/// A term of a sum: its numeric coefficient and the factors it multiplies,
/// by which like terms are found: `2 x y` is `2` and `[x, y]`, `x` is 1 and
/// `[x]`.
struct Term<'e> {
    coefficient: Number,
    rest: &'e [Expr],
    term: &'e Expr,
}

impl<'e> Term<'e> {
    fn of(term: &'e Expr) -> Term<'e> {
        if term.has_head(system::Times) {
            let args = term.args();
            if let [first, rest @ ..] = args
                && let Some(n) = first.as_number()
                && !rest.is_empty()
            {
                return Term {
                    coefficient: n.clone(),
                    rest,
                    term,
                };
            }
            return Term {
                coefficient: Number::ONE,
                rest: args,
                term,
            };
        }
        Term {
            coefficient: Number::ONE,
            rest: slice::from_ref(term),
            term,
        }
    }
}

/// `c` times the factors `rest`: `rest` alone for an exact 1.
fn scaled(c: Number, rest: &[Expr]) -> Expr {
    if c.is_one() && c.is_exact() {
        return match rest {
            [x] => x.clone(),
            _ => Expr::normal(system::Times, rest.iter().cloned()),
        };
    }
    let mut args = Vec::with_capacity(rest.len() + 1);
    args.push(Expr::number(c));
    args.extend(rest.iter().cloned());
    Expr::normal(system::Times, args)
}

/// `Plus[a, b, …]`: the sum, numbers combined and like terms collected
/// (see the module documentation).
fn plus(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let args = e.args();
    match args {
        [] => return Ok(Outcome::Value(Expr::number(0))),
        [x] => return Ok(Outcome::Value(x.clone())),
        _ => {}
    }
    if let Some(outcome) = numeric_arguments(ev, e)? {
        return Ok(outcome);
    }
    if args.iter().any(is_infinity) {
        return Ok(infinite_sum(e));
    }
    let many = args.len() >= TREE_FROM;
    let mut total = match many.then(|| combined(args, Number::checked_add)).flatten() {
        Some(Ok(total)) => Some(total),
        Some(Err(error)) => return Ok(number_failure(error, e).into()),
        None => None,
    };
    let mut numbers = 0;
    // Made at the first term that is not a number: a sum of numbers, the
    // commonest, allocates nothing but its value.
    let mut terms: Vec<Term<'_>> = Vec::new();
    for (i, a) in args.iter().enumerate() {
        match a.as_number() {
            Some(_) if many => numbers += 1,
            Some(n) => {
                numbers += 1;
                total = Some(match total {
                    None => n.clone(),
                    Some(t) => match t.checked_add(n) {
                        Ok(sum) => sum,
                        Err(error) => return Ok(number_failure(error, e).into()),
                    },
                });
            }
            None => {
                if terms.capacity() == 0 {
                    terms.reserve_exact(args.len() - i);
                }
                terms.push(Term::of(a));
            }
        }
    }
    if terms.is_empty() {
        let total = total.expect("two numbers or more");
        return Ok(Outcome::Value(Expr::number(total)));
    }
    // Like terms are next to each other once sorted by their factors.
    terms.sort_by(|a, b| a.rest.cmp(b.rest));
    let mut collected: Vec<Expr> = Vec::with_capacity(terms.len() + 1);
    let mut merged = false;
    let mut i = 0;
    while i < terms.len() {
        let rest = terms[i].rest;
        let mut j = i + 1;
        while j < terms.len() && terms[j].rest == rest {
            j += 1;
        }
        if j == i + 1 {
            collected.push(terms[i].term.clone());
        } else {
            merged = true;
            let mut c = terms[i].coefficient.clone();
            for t in &terms[i + 1..j] {
                c = match c.checked_add(&t.coefficient) {
                    Ok(c) => c,
                    Err(error) => return Ok(number_failure(error, e).into()),
                };
            }
            if c.is_zero() {
                // An inexact 0 stays, as a number: `2. x - 2. x` is `0.`.
                if !c.is_exact() {
                    numbers += 1;
                    total = Some(match total {
                        None => c,
                        Some(t) => t.checked_add(&c).unwrap_or(t),
                    });
                }
            } else {
                collected.push(scaled(c, rest));
            }
        }
        i = j;
    }
    let exact_zero = total.as_ref().is_some_and(|t| t.is_zero() && t.is_exact());
    if !merged && numbers <= 1 && !exact_zero {
        return Ok(Outcome::Unevaluated);
    }
    let mut new_args = Vec::with_capacity(collected.len() + 1);
    if let Some(t) = total
        && !(t.is_zero() && t.is_exact())
    {
        new_args.push(Expr::number(t));
    }
    new_args.extend(collected);
    let value = match new_args.len() {
        0 => Expr::number(0),
        1 => new_args.pop().expect("one term"),
        _ => Expr::normal(system::Plus, new_args),
    };
    Ok(changed(value, e))
}

/// The number of arguments from which [`combined`] adds or multiplies the
/// numbers among them, before the other terms or factors are looked at.
const TREE_FROM: usize = 8;

/// The sum or product (`op`) of the numbers among `args`; `None` if there
/// are none. Exact numbers are combined in a balanced tree, which gives
/// the same value and keeps the operands of like size: `1 + 1/2 + … +
/// 1/1000` and `1000!` take a few operations on large numbers instead of a
/// thousand. Inexact ones are combined in order, as Mathematica does,
/// since their rounding depends on it.
fn combined(
    args: &[Expr],
    op: fn(&Number, &Number) -> Result<Number, NumError>,
) -> Option<Result<Number, NumError>> {
    let numbers: Vec<&Number> = args.iter().filter_map(Expr::as_number).collect();
    let (first, rest) = numbers.split_first()?;
    if !numbers.iter().all(|n| n.is_exact()) {
        let mut value = (*first).clone();
        for n in rest {
            value = match op(&value, n) {
                Ok(value) => value,
                Err(error) => return Some(Err(error)),
            };
        }
        return Some(Ok(value));
    }
    fn tree(
        numbers: &[&Number],
        op: fn(&Number, &Number) -> Result<Number, NumError>,
    ) -> Result<Number, NumError> {
        match numbers {
            [n] => Ok((*n).clone()),
            _ => {
                let (a, b) = numbers.split_at(numbers.len() / 2);
                op(&tree(a, op)?, &tree(b, op)?)
            }
        }
    }
    Some(tree(&numbers, op))
}

/// A sum with an infinity among its terms: the finite terms go, equal
/// infinities merge, and opposite ones are indeterminate.
fn infinite_sum(e: &Expr) -> Outcome {
    let mut kept: Vec<&Expr> = Vec::new();
    let mut directions: Vec<&Number> = Vec::new();
    for a in e.args() {
        if !is_infinite(a) {
            continue;
        }
        if let Some(d) = direction(a).and_then(Expr::as_number) {
            if directions.contains(&d) {
                continue;
            }
            let opposite = directions
                .iter()
                .any(|other| other.checked_add(d).is_ok_and(|sum| sum.is_zero()));
            if opposite {
                return indeterminate_failure(e);
            }
            directions.push(d);
        }
        kept.push(a);
    }
    let value = match kept.as_slice() {
        [x] => (*x).clone(),
        _ => Expr::normal(system::Plus, kept.into_iter().cloned()),
    };
    changed(value, e)
}

/// A factor of a product: its base and exponent, by which like factors are
/// found: `x^2` is `x` and 2, `x` is `x` and 1.
struct Factor<'e> {
    base: &'e Expr,
    exponent: Exponent<'e>,
    factor: &'e Expr,
}

enum Exponent<'e> {
    Number(Number),
    Other(&'e Expr),
}

impl<'e> Factor<'e> {
    fn of(factor: &'e Expr) -> Factor<'e> {
        if let [base, exponent] = factor.args()
            && factor.has_head(system::Power)
        {
            return Factor {
                base,
                exponent: match exponent.as_number() {
                    Some(n) => Exponent::Number(n.clone()),
                    None => Exponent::Other(exponent),
                },
                factor,
            };
        }
        Factor {
            base: factor,
            exponent: Exponent::Number(Number::ONE),
            factor,
        }
    }
}

/// `Times[a, b, …]`: the product, numbers combined and like factors
/// collected (see the module documentation).
fn times(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let args = e.args();
    match args {
        [] => return Ok(Outcome::Value(Expr::number(1))),
        [x] => return Ok(Outcome::Value(x.clone())),
        [c, sum] if sum.has_head(system::Plus) => {
            if let Some(value) = minus_sum(c, sum) {
                return Ok(Outcome::Value(value));
            }
        }
        _ => {}
    }
    if let Some(outcome) = numeric_arguments(ev, e)? {
        return Ok(outcome);
    }
    let many = args.len() >= TREE_FROM;
    let mut coefficient = match many.then(|| combined(args, Number::checked_mul)).flatten() {
        Some(Ok(product)) => Some(product),
        Some(Err(error)) => return Ok(number_failure(error, e).into()),
        None => None,
    };
    let mut numbers = 0;
    // Made at the first factor that is not a number: a product of
    // numbers, the commonest, allocates nothing but its value.
    let mut factors: Vec<Factor<'_>> = Vec::new();
    // Powers of numbers wait for `Power`, and infinities are apart.
    let mut others: Vec<&Expr> = Vec::new();
    let mut infinities = false;
    for (i, a) in args.iter().enumerate() {
        if a.as_number().is_some() && many {
            numbers += 1;
        } else if let Some(n) = a.as_number() {
            numbers += 1;
            coefficient = Some(match coefficient {
                None => n.clone(),
                Some(c) => match c.checked_mul(n) {
                    Ok(product) => product,
                    Err(error) => return Ok(number_failure(error, e).into()),
                },
            });
        } else if is_infinity(a) {
            infinities = true;
        } else {
            let factor = Factor::of(a);
            if factor.base.as_number().is_some() {
                others.push(a);
            } else {
                if factors.capacity() == 0 {
                    factors.reserve_exact(args.len() - i);
                }
                factors.push(factor);
            }
        }
    }
    if let Some(c) = &coefficient
        && c.is_zero()
    {
        // `0 x` is 0 and `0. x` is `0.`, but `0 Infinity` has no value.
        return Ok(if infinities {
            indeterminate_failure(e)
        } else {
            Outcome::Value(Expr::number(c.clone()))
        });
    }
    if infinities {
        return infinite_product(ev, e, coefficient);
    }
    if factors.is_empty() && others.is_empty() {
        let product = coefficient.expect("two numbers or more");
        return Ok(Outcome::Value(Expr::number(product)));
    }
    let mut powers: Option<Vec<Expr>> = None;
    if !others.is_empty() {
        match products::combine(ev, coefficient.as_ref(), &others)? {
            Ok(Some(product)) => {
                coefficient = product.coefficient;
                powers = Some(product.powers);
            }
            Ok(None) => {}
            Err(error) => return Ok(number_failure(error, e).into()),
        }
    }
    factors.sort_by(|a, b| a.base.cmp(b.base));
    let mut collected: Vec<Expr> = Vec::with_capacity(factors.len() + others.len() + 1);
    let mut merged = false;
    let mut i = 0;
    while i < factors.len() {
        let base = factors[i].base;
        let mut j = i + 1;
        while j < factors.len() && factors[j].base == base {
            j += 1;
        }
        if j == i + 1 {
            collected.push(factors[i].factor.clone());
        } else {
            merged = true;
            let exponent = match sum_of_exponents(ev, &factors[i..j]) {
                Ok(exponent) => exponent?,
                Err(error) => return Ok(number_failure(error, e).into()),
            };
            match exponent.as_number() {
                Some(n) if n.is_zero() && n.is_exact() => {}
                Some(n) if n.is_one() && n.is_exact() => collected.push(base.clone()),
                _ => collected.push(Expr::normal(system::Power, [base.clone(), exponent])),
            }
        }
        i = j;
    }
    let exact_one = coefficient
        .as_ref()
        .is_some_and(|c| c.is_one() && c.is_exact());
    if !merged && powers.is_none() && numbers <= 1 && !exact_one {
        return Ok(Outcome::Unevaluated);
    }
    let mut new_args = Vec::with_capacity(collected.len() + others.len() + 1);
    if let Some(c) = coefficient
        && !(c.is_one() && c.is_exact())
    {
        new_args.push(Expr::number(c));
    }
    match powers {
        Some(powers) => new_args.extend(powers),
        None => new_args.extend(others.into_iter().cloned()),
    }
    new_args.extend(collected);
    let value = match new_args.len() {
        0 => Expr::number(1),
        1 => new_args.pop().expect("one factor"),
        _ => Expr::normal(system::Times, new_args),
    };
    Ok(changed(value, e))
}

/// `c sum` with the sign of `c` taken into `sum`, when `c` is a rational
/// with numerator -1: `-(a + b)` is `-a - b`, `-1/2 (a + b)` is
/// `1/2 (-a - b)`.
fn minus_sum(c: &Expr, sum: &Expr) -> Option<Expr> {
    let n = c.as_number()?;
    let denominator = if *n == Number::MINUS_ONE {
        None
    } else {
        let q = n.as_rational().filter(|q| q.numer().to_i64() == Some(-1))?;
        Some(q.denom())
    };
    let minus_one = Expr::number(-1);
    let terms = sum
        .args()
        .iter()
        .map(|t| Expr::normal(system::Times, [minus_one.clone(), t.clone()]));
    let negated = Expr::normal(system::Plus, terms);
    Some(match denominator {
        None => negated,
        Some(_) => Expr::normal(system::Times, [Expr::number(-n), negated]),
    })
}

/// The sum of the exponents of `factors`, which have the same base: added
/// as numbers when they all are, else `Plus[…]` evaluated.
fn sum_of_exponents(
    ev: &mut Evaluator<'_>,
    factors: &[Factor<'_>],
) -> Result<eval::Result<Expr>, NumError> {
    let mut sum = Number::ZERO;
    let mut symbolic: Vec<Expr> = Vec::new();
    for f in factors {
        match &f.exponent {
            Exponent::Number(n) => sum = sum.checked_add(n)?,
            Exponent::Other(x) => symbolic.push((*x).clone()),
        }
    }
    if symbolic.is_empty() {
        return Ok(Ok(Expr::number(sum)));
    }
    if !(sum.is_zero() && sum.is_exact()) {
        symbolic.insert(0, Expr::number(sum));
    }
    Ok(ev.evaluate_nested(&Expr::normal(system::Plus, symbolic)))
}

/// A product with an infinity among its factors: the numeric coefficient
/// and the numeric directions multiply into one direction
/// (`I x Infinity` is `x DirectedInfinity[I]`); with symbolic directions,
/// a positive coefficient goes (`2 DirectedInfinity[x]` is
/// `DirectedInfinity[x]`), as in Mathematica, and another one stays. Real
/// numeric factors go into the coefficient as their sign, from their
/// machine value (`(1 - Pi) Infinity` is `-Infinity`).
fn infinite_product(
    ev: &mut Evaluator<'_>,
    e: &Expr,
    mut coefficient: Option<Number>,
) -> eval::Result<Outcome> {
    let mut direction_number = Number::ONE;
    let mut symbolic: Vec<Expr> = Vec::new();
    let mut rest: Vec<Expr> = Vec::new();
    for a in e.args() {
        if a.as_number().is_some() {
            continue;
        }
        match direction(a) {
            Some(d) => match d.as_number() {
                Some(n) => match direction_number.checked_mul(n) {
                    Ok(product) => direction_number = product,
                    Err(error) => return Ok(number_failure(error, e).into()),
                },
                None => symbolic.push(d.clone()),
            },
            None => match machine_sign(ev, a)? {
                Some(core::cmp::Ordering::Greater) => {}
                Some(_) => {
                    coefficient = Some(match coefficient {
                        None => Number::MINUS_ONE,
                        Some(c) => -c,
                    });
                }
                None => rest.push(a.clone()),
            },
        }
    }
    let mut outside = None;
    if let Some(c) = coefficient {
        if symbolic.is_empty() || (!c.is_complex() && c.is_positive()) {
            if symbolic.is_empty() {
                direction_number = match direction_number.checked_mul(&c) {
                    Ok(product) => product,
                    Err(error) => return Ok(number_failure(error, e).into()),
                };
            }
        } else {
            outside = Some(c);
        }
    }
    let direction = if symbolic.is_empty() {
        Expr::number(direction_number)
    } else {
        if !(direction_number.is_one() && direction_number.is_exact()) {
            symbolic.insert(0, Expr::number(direction_number));
        }
        match symbolic.len() {
            1 => symbolic.pop().expect("one direction"),
            _ => Expr::normal(system::Times, symbolic),
        }
    };
    let mut new_args = Vec::with_capacity(rest.len() + 2);
    if let Some(c) = outside {
        new_args.push(Expr::number(c));
    }
    new_args.extend(rest);
    new_args.push(Expr::normal(system::DirectedInfinity, [direction]));
    if new_args.len() > 1 && same_factors(&new_args, e.args()) {
        return Ok(Outcome::Unevaluated);
    }
    let value = match new_args.len() {
        1 => new_args.pop().expect("one factor"),
        _ => Expr::normal(system::Times, new_args),
    };
    Ok(changed(value, e))
}

/// Whether `factors`, in any order, are `args`, which are sorted: the
/// product would sort back into the call it came from.
fn same_factors(factors: &[Expr], args: &[Expr]) -> bool {
    let mut sorted = factors.to_vec();
    sorted.sort();
    sorted == args
}
