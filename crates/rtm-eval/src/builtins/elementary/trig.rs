// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The exact values and symmetries of `Sin`, `Cos` and `Tan` (checked
//! against Mathematica 15):
//!
//! - an argument whose first term is negative comes out: `Sin[-x]` is
//!   `-Sin[x]`, `Cos[-x]` is `Cos[x]`, `Sin[-x + y]` is `-Sin[x - y]`,
//!   `Sin[x - Pi/6]` is `-Sin[Pi/6 - x]`;
//! - a term `c Pi` for a rational `c` goes into `(-1, 1]` (into
//!   `(-1/2, 1/2]` for `Tan`), and then into `[-1/4, 1/4]` for `Sin` and
//!   `Cos`, which swap: `Sin[x + Pi]` is `-Sin[x]`, `Sin[x + Pi/2]` is
//!   `Cos[x]`, `Sin[x + Pi/3]` is `Cos[Pi/6 - x]`, `Sin[8 Pi/7]` is
//!   `-Sin[Pi/7]`, `Cos[3 Pi/7]` is `Sin[Pi/14]`;
//! - multiples of `Pi/12` and `Pi/10` have radicals: `Sin[Pi/6]` is 1/2,
//!   `Cos[Pi/5]` is `(1 + Sqrt[5])/4`, `Tan[5 Pi/12]` is `2 + Sqrt[3]`;
//!   others stay, `Sin[Pi/8]`, `Sin[Pi/7]`;
//! - `Tan[Pi/2]` fails with `General::infy` (Mathematica's
//!   `ComplexInfinity`); `Sin[I Infinity]` is `DirectedInfinity[I]`,
//!   `Cos[I Infinity]` is `Infinity` and `Tan[I Infinity]` is `I`. The
//!   real infinities have Mathematica's `Interval[{-1, 1}]` as their
//!   values, not available yet.
//!
//! Mathematica writes some of these with `Cot`, `Sinh`, `Cosh` and
//! `Tanh`, which RT-Math does not have yet: `Tan[x + Pi/3]` and
//! `Tan[5 Pi/7]` stay `Tan`s where Mathematica gives `Cot[Pi/6 - x]` and
//! `-Cot[3 Pi/14]`, and `Sin[I x]` stays where it gives `I Sinh[x]`.

use rtm_core::{Expr, SymbolId, system};
use rtm_lang::Contexts;
use rtm_num::{Integer, Number, Rational};

use super::infinite_failure;
use super::log::rational;
use crate::builtins::arithmetic::direction;
use crate::builtins::numeric::machine_value;
use crate::builtins::{Outcome, unavailable_call};
use crate::eval::{self, Evaluator};
use crate::failure::Failure;

/// A trigonometric function.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Trig {
    Sin,
    Cos,
    Tan,
}

impl Trig {
    pub(super) fn symbol(self) -> SymbolId {
        match self {
            Trig::Sin => system::Sin,
            Trig::Cos => system::Cos,
            Trig::Tan => system::Tan,
        }
    }
}

/// The value of `e`, `f[x]` for an exact `x`, if a rule gives one.
pub(super) fn exact(
    ev: &mut Evaluator<'_>,
    f: Trig,
    e: &Expr,
    x: &Expr,
) -> eval::Result<Option<Outcome>> {
    if let Some(d) = direction(x) {
        return infinite(ev, f, e, d);
    }
    // The poles of Tan, named as called: Tan[3 Pi/2].
    if f == Trig::Tan
        && let Some((c, rest)) = pi_part(x)
        && rest.is_empty()
        && reduce(&c, &Rational::from(Integer::from(1))) == ratio(1, 2)
    {
        return Ok(Some(infinite_failure(e)));
    }
    if negative(x) {
        let minus =
            ev.evaluate_nested(&Expr::normal(system::Times, [Expr::number(-1), x.clone()]))?;
        if negative(&minus) {
            return Ok(None);
        }
        let call = Expr::normal(f.symbol(), [minus]);
        return Ok(Some(Outcome::Value(match f {
            Trig::Cos => call,
            Trig::Sin | Trig::Tan => Expr::normal(system::Times, [Expr::number(-1), call]),
        })));
    }
    if x.as_number().is_some_and(Number::is_zero) {
        return Ok(table(f, &Rational::from(Integer::from(0))).map(Outcome::Value));
    }
    let Some((c, rest)) = pi_part(x) else {
        return Ok(None);
    };
    let period = Rational::from(Integer::from(if f == Trig::Tan { 1 } else { 2 }));
    let reduced = reduce(&c, &period);
    if reduced != c {
        return Ok(Some(Outcome::Value(call(f, &reduced, &rest, false))));
    }
    Ok(match f {
        Trig::Sin | Trig::Cos => quadrant(f, &c, &rest),
        Trig::Tan => tangent(e, &c, &rest),
    })
}

/// `f[c Pi + rest]` for `Sin` and `Cos` and `c` in `(-1, 1]`: into
/// `[-1/4, 1/4]`, where the radicals are.
fn quadrant(f: Trig, c: &Rational, rest: &[Expr]) -> Option<Outcome> {
    let one = Rational::from(Integer::from(1));
    let half = ratio(1, 2);
    let quarter = ratio(1, 4);
    let other = match f {
        Trig::Sin => Trig::Cos,
        _ => Trig::Sin,
    };
    let (g, coefficient, negate_rest, minus) = if *c > half {
        // sin(π - θ) = sin θ, cos(π - θ) = -cos θ.
        (f, &one - c, true, f == Trig::Cos)
    } else if *c > quarter {
        // sin(π/2 - θ) = cos θ, cos(π/2 - θ) = sin θ.
        (other, &half - c, true, false)
    } else if *c < -&half {
        // sin(θ + π) = -sin θ, cos(θ + π) = -cos θ.
        (f, c + &one, false, true)
    } else if *c < -&quarter {
        // sin(θ - π/2) = -cos θ, cos(θ - π/2) = sin θ.
        (other, c + &half, false, f == Trig::Sin)
    } else {
        return rest
            .is_empty()
            .then(|| table(f, c))
            .flatten()
            .map(Outcome::Value);
    };
    let value = call(g, &coefficient, rest, negate_rest);
    Some(Outcome::Value(if minus {
        Expr::normal(system::Times, [Expr::number(-1), value])
    } else {
        value
    }))
}

/// `Tan[c Pi]` for `c` in `(-1/2, 1/2]`: a radical, or `General::infy`
/// for `Tan[Pi/2]`.
fn tangent(e: &Expr, c: &Rational, rest: &[Expr]) -> Option<Outcome> {
    if !rest.is_empty() {
        return None;
    }
    if *c == ratio(1, 2) {
        return Some(infinite_failure(e));
    }
    table(Trig::Tan, c).map(Outcome::Value)
}

/// `f[c Pi ± rest]`.
fn call(f: Trig, c: &Rational, rest: &[Expr], negate_rest: bool) -> Expr {
    let pi = Expr::normal(
        system::Times,
        [
            Expr::number(Number::from(c.clone())),
            Expr::symbol(system::Pi),
        ],
    );
    let mut terms = vec![pi];
    terms.extend(rest.iter().map(|t| {
        if negate_rest {
            Expr::normal(system::Times, [Expr::number(-1), t.clone()])
        } else {
            t.clone()
        }
    }));
    let argument = match terms.len() {
        1 => terms.pop().expect("one term"),
        _ => Expr::normal(system::Plus, terms),
    };
    Expr::normal(f.symbol(), [argument])
}

/// `c` minus the multiple of `period` that brings it into
/// `(-period/2, period/2]`.
fn reduce(c: &Rational, period: &Rational) -> Rational {
    // c - p ceil(c/p - 1/2), with ceil(t) = -floor(-t).
    let t = &c.checked_div(period).expect("a period") - &ratio(1, 2);
    let ceil = -Rational::from((-t).floor());
    c - &(period * &ceil)
}

/// The rational `c` and the other terms of `x = c Pi + rest`.
fn pi_part(x: &Expr) -> Option<(Rational, Vec<Expr>)> {
    let coefficient = |t: &Expr| -> Option<Rational> {
        if t.as_symbol() == Some(system::Pi) {
            return Some(Rational::from(Integer::from(1)));
        }
        match t.args() {
            [c, pi] if t.has_head(system::Times) && pi.as_symbol() == Some(system::Pi) => {
                rational(c.as_number()?)
            }
            _ => None,
        }
    };
    if let Some(c) = coefficient(x) {
        return Some((c, Vec::new()));
    }
    if !x.has_head(system::Plus) {
        return None;
    }
    // Plus collects the multiples of Pi into one term.
    let args = x.args();
    let i = args.iter().position(|t| coefficient(t).is_some())?;
    let c = coefficient(&args[i]).expect("a coefficient");
    let rest = args[..i].iter().chain(&args[i + 1..]).cloned().collect();
    Some((c, rest))
}

/// Whether the first term of `x`, in Mathematica's order, is negative: a
/// negative number (a complex one with a negative real part, or no real
/// part and a negative imaginary one), or a product with one in front.
fn negative(x: &Expr) -> bool {
    if let Some(n) = x.as_number() {
        return if n.is_complex() {
            let re = n.re();
            re.is_negative() || (re.is_zero() && n.im().is_negative())
        } else {
            n.is_negative()
        };
    }
    // The first term or factor in Mathematica's order, as printed.
    let first = x.args().iter().min_by(|a, b| a.user_cmp(b));
    match first {
        Some(first) if x.has_head(system::Times) => first.as_number().is_some() && negative(first),
        Some(first) if x.has_head(system::Plus) => negative(first),
        _ => false,
    }
}

/// `f[DirectedInfinity[d]]`, for a numeric `d` from its machine value
/// when it is not a number.
fn infinite(ev: &mut Evaluator<'_>, f: Trig, e: &Expr, d: &Expr) -> eval::Result<Option<Outcome>> {
    let Some(n) = d.as_number() else {
        return Ok(match machine_value(ev, d)? {
            Some(v) if !v.is_complex() => Some(unavailable_call(e).into()),
            Some(v) if !v.re().is_zero() => {
                Some(Failure::new(system::General, "infy", [e.clone()]).into())
            }
            _ => None,
        });
    };
    Ok(Some(infinite_number(f, e, d, n)))
}

/// `f[DirectedInfinity[n]]` for a number `n`.
fn infinite_number(f: Trig, e: &Expr, d: &Expr, n: &Number) -> Outcome {
    if !n.is_complex() {
        // Mathematica's Interval[{-1, 1}] and Interval[{-Infinity, Infinity}].
        return unavailable_call(e).into();
    }
    if n.re().is_zero() {
        // ±I Infinity: sin and tan keep the direction, cos is positive.
        return Outcome::Value(match f {
            Trig::Sin => Expr::normal(system::DirectedInfinity, [d.clone()]),
            Trig::Cos => Expr::normal(system::DirectedInfinity, [Expr::number(1)]),
            Trig::Tan => d.clone(),
        });
    }
    // Mathematica's ComplexInfinity.
    Failure::new(system::General, "infy", [e.clone()]).into()
}

/// `f[c Pi]` for `c` in `[0, 1/4]` (and in `(1/4, 1/2)` for `Tan`) when it
/// is a radical, in Mathematica's form.
fn table(f: Trig, c: &Rational) -> Option<Expr> {
    let (p, q) = (c.numer().to_i64()?, c.denom().to_i64()?);
    let text = match (f, p, q) {
        (_, 0, _) if f != Trig::Cos => "0",
        (Trig::Cos, 0, _) => "1",
        (Trig::Sin, 1, 12) => "(-1 + Sqrt[3])/(2*Sqrt[2])",
        (Trig::Sin, 1, 10) => "(-1 + Sqrt[5])/4",
        (Trig::Sin, 1, 6) => "1/2",
        (Trig::Sin, 1, 5) => "Sqrt[5/8 - Sqrt[5]/8]",
        (Trig::Sin | Trig::Cos, 1, 4) => "1/Sqrt[2]",
        (Trig::Cos, 1, 12) => "(1 + Sqrt[3])/(2*Sqrt[2])",
        (Trig::Cos, 1, 10) => "Sqrt[5/8 + Sqrt[5]/8]",
        (Trig::Cos, 1, 6) => "Sqrt[3]/2",
        (Trig::Cos, 1, 5) => "(1 + Sqrt[5])/4",
        (Trig::Tan, 1, 12) => "2 - Sqrt[3]",
        (Trig::Tan, 1, 10) => "Sqrt[1 - 2/Sqrt[5]]",
        (Trig::Tan, 1, 6) => "1/Sqrt[3]",
        (Trig::Tan, 1, 5) => "Sqrt[5 - 2*Sqrt[5]]",
        (Trig::Tan, 1, 4) => "1",
        (Trig::Tan, 3, 10) => "Sqrt[1 + 2/Sqrt[5]]",
        (Trig::Tan, 1, 3) => "Sqrt[3]",
        (Trig::Tan, 2, 5) => "Sqrt[5 + 2*Sqrt[5]]",
        (Trig::Tan, 5, 12) => "2 + Sqrt[3]",
        _ => return None,
    };
    Some(rtm_lang::parse(text, &Contexts::default()).expect("a table value"))
}

fn ratio(p: i64, q: i64) -> Rational {
    Rational::new(Integer::from(p), Integer::from(q)).expect("not 0")
}
