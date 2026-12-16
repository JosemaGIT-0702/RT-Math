// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The exact values of `Log` (checked against Mathematica 15):
//!
//! - `Log[1]` is 0 and the logarithm of any infinity is `Infinity`.
//!   `Log[0]` fails with `General::infy` (Mathematica's `-Infinity` is a
//!   limit, which `Limit` will give), as does `Log[b, z]` with an exact 0;
//! - a fraction below 1 gives `Log[1/2] == -Log[2]`; a negative number,
//!   or a negative number times a positive numeric expression, gives
//!   `Log[-2] == I Pi + Log[2]`, `Log[-Pi] == I Pi + Log[Pi]`; an imaginary
//!   number gives `Log[2 I] == (I/2) Pi + Log[2]`, as does an imaginary
//!   number times a power of `E`: `Log[I E] == 1 + (I/2) Pi`;
//! - `Log[E^w]` is `w` for a numeric `w`, moved into the principal branch:
//!   `Log[E^(4 I)] == 4 I - 2 I Pi`, and so is `Log[c E^w]` for `c` -1 or
//!   `±I`: `Log[-E^(I Pi/3)] == -(2 I/3) Pi`;
//! - a root of a rational or imaginary number gives `Log[2^(2/3)] ==
//!   (2 Log[2])/3`, `Log[(-2)^(1/3)] == (I Pi + Log[2])/3`;
//! - `Log[b, b]` is 1; `Log[b, z]` is the exponent `r` when `z` is `b^r`
//!   for a positive rational `b` and a rational power `z` of one
//!   (`Log[8, 4] == 2/3`, `Log[2, Sqrt[2]] == 1/2`), and when `z` is
//!   `b^r` for a positive numeric `b` and a rational `r`
//!   (`Log[Pi, Pi^2] == 2`).
//!
//! Other arguments stay: `Log[8]`, `Log[3/2]`, `Log[1 + I]`, `Log[-x]`,
//! `Log[I Pi]`, `Log[2 Sqrt[2]]`.
//!
//! Signs and branches of numeric expressions come from their machine
//! values, when trusted (see `numeric::machine_value`); an imaginary part
//! that is an exact multiple of π decides the branch exactly
//! (`Log[-E^2] == 2 + I Pi`).

use core::f64::consts::PI;

use rtm_core::{Expr, system};
use rtm_num::{Integer, Number, Rational};

use crate::builtins::numeric::{MARGIN, machine_sign, machine_value};
use crate::eval::{self, Evaluator};

/// The value of `Log[z]` for an exact `z`, if it has one.
pub(super) fn exact(ev: &mut Evaluator<'_>, z: &Expr) -> eval::Result<Option<Expr>> {
    if let Some(n) = z.as_number() {
        return Ok(number(n));
    }
    if z.has_head(system::DirectedInfinity) {
        return Ok(Some(Expr::symbol(system::Infinity)));
    }
    if z.as_symbol() == Some(system::E) {
        return Ok(Some(Expr::number(1)));
    }
    if let [b, w] = z.args()
        && z.has_head(system::Power)
    {
        if b.as_symbol() == Some(system::E) {
            return principal(ev, w);
        }
        return Ok(root(b, w));
    }
    if z.has_head(system::Times) {
        return times(ev, z);
    }
    Ok(None)
}

/// `Log[n]` for an exact number `n` other than 0.
fn number(n: &Number) -> Option<Expr> {
    if n.is_one() {
        return Some(Expr::number(0));
    }
    if n.is_complex() {
        // k I: ±(I/2) Pi + Log[|k|].
        if !n.re().is_zero() {
            return None;
        }
        let k = n.im();
        let half = Expr::number(Number::i().checked_div(&Number::from(2)).expect("I/2"));
        let quarter = if k.is_negative() {
            Expr::normal(system::Times, [Expr::number(-1), half])
        } else {
            half
        };
        let k = if k.is_negative() { -k } else { k };
        return Some(plus(
            Expr::normal(system::Times, [quarter, Expr::symbol(system::Pi)]),
            log(Expr::number(k)),
        ));
    }
    if n.is_negative() {
        return Some(plus(i_pi(), log(Expr::number(-n.clone()))));
    }
    // A positive fraction below 1: -Log[1/n].
    let r = n.as_rational()?;
    if r.numer() < r.denom() {
        let reciprocal = Number::from(r.recip().expect("not 0"));
        return Some(minus(log(Expr::number(reciprocal))));
    }
    None
}

/// `Log[E^w]`: `w` for a numeric `w`, minus the multiple of `2 I Pi` that
/// brings its imaginary part into `(-π, π]`.
fn principal(ev: &mut Evaluator<'_>, w: &Expr) -> eval::Result<Option<Expr>> {
    let k = if let Some(r) = pi_multiple(ev, w)? {
        // y = rπ exactly: r - 2k in (-1, 1].
        -((1.0 - r) / 2.0).floor()
    } else {
        let Some(value) = machine_value(ev, w)? else {
            return Ok(None);
        };
        let Some(y) = value.im().to_machine().as_real().and_then(|y| y.to_f64()) else {
            return Ok(None);
        };
        // y - 2πk in (-π, π], decided only away from the odd multiples of
        // π, where the branch changes, and for |y| up to 2^20.
        let t = (PI - y) / (2.0 * PI);
        if y.abs() > 1_048_576.0 || (t - t.round()).abs() * 2.0 * PI < MARGIN {
            return Ok(None);
        }
        -t.floor()
    };
    if k == 0.0 {
        return Ok(Some(w.clone()));
    }
    let shift = Expr::normal(
        system::Times,
        [
            Expr::number(Number::from(-2 * k as i64)),
            Expr::number(Number::i()),
            Expr::symbol(system::Pi),
        ],
    );
    Ok(Some(plus(w.clone(), shift)))
}

/// `r` when the imaginary part of the numeric `w` is exactly `rπ`: its
/// terms `c Pi` for exact numbers `c` have imaginary parts adding to `r`,
/// and the others have a real machine value. Only for `|r| < 2^20` and
/// denominators below 2^20, where an `f64` tells the branch exactly.
fn pi_multiple(ev: &mut Evaluator<'_>, w: &Expr) -> eval::Result<Option<f64>> {
    let terms: &[Expr] = if w.has_head(system::Plus) {
        w.args()
    } else {
        core::slice::from_ref(w)
    };
    let mut r = Number::ZERO;
    let mut others: Vec<Expr> = Vec::new();
    for t in terms {
        if let [c, pi] = t.args()
            && t.has_head(system::Times)
            && pi.as_symbol() == Some(system::Pi)
            && let Some(c) = c.as_number().filter(|c| c.is_exact())
        {
            r = r.checked_add(&c.im()).expect("exact");
        } else {
            others.push(t.clone());
        }
    }
    if !others.is_empty() {
        let rest = Expr::normal(system::Plus, others);
        if machine_value(ev, &rest)?.is_none_or(|v| v.is_complex()) {
            return Ok(None);
        }
    }
    let (numer, denom) = match (r.as_integer(), r.as_rational()) {
        (Some(i), _) => (i.to_i64(), Some(1)),
        (_, Some(q)) => (q.numer().to_i64(), q.denom().to_i64()),
        _ => return Ok(None),
    };
    let limit = 1 << 20;
    Ok(match (numer, denom) {
        (Some(p), Some(q)) if q < limit && (p / q).abs() < limit => Some(p as f64 / q as f64),
        _ => None,
    })
}

/// `Log[c^s]` for a rational or imaginary `c` and a rational `s` with
/// `|s| < 1`: `s Log[c]`, which stays in the principal branch.
fn root(c: &Expr, s: &Expr) -> Option<Expr> {
    let c = c.as_number()?;
    let simple = c.is_exact() && (!c.is_complex() || c.re().is_zero());
    let s = s.as_number()?.as_rational()?;
    if !simple || s.numer().abs() >= *s.denom() {
        return None;
    }
    Some(Expr::normal(
        system::Times,
        [
            Expr::number(Number::from(s.clone())),
            log(Expr::number(c.clone())),
        ],
    ))
}

/// `Log[c w]`: `I Pi + Log[-c w]` for a negative rational `c` and a
/// positive numeric `w`, and `±(I/2) Pi + Log[|c| w]` for an imaginary `c`
/// and a power of `E`.
fn times(ev: &mut Evaluator<'_>, z: &Expr) -> eval::Result<Option<Expr>> {
    let [c, rest @ ..] = z.args() else {
        return Ok(None);
    };
    let Some(c) = c.as_number().filter(|c| c.is_exact()) else {
        return Ok(None);
    };
    let others = || -> Expr {
        match rest {
            [w] => w.clone(),
            _ => Expr::normal(system::Times, rest.iter().cloned()),
        }
    };
    // A unit times a power of E: Log[-E^(I Pi/3)] == -(2 I/3) Pi.
    if let [power] = rest
        && let [base, w] = power.args()
        && power.has_head(system::Power)
        && base.as_symbol() == Some(system::E)
        && let Some(log_c) = unit_log(c)
    {
        let sum = ev.evaluate_nested(&plus(log_c, w.clone()))?;
        return principal(ev, &sum);
    }
    if !c.is_complex() && c.is_negative() {
        let w = others();
        let positive = machine_sign(ev, &w)? == Some(core::cmp::Ordering::Greater);
        if !positive {
            return Ok(None);
        }
        let magnitude = Expr::normal(system::Times, [Expr::number(-c.clone()), w]);
        return Ok(Some(plus(i_pi(), log(magnitude))));
    }
    if c.is_complex() && c.re().is_zero() {
        let powers_of_e = rest.iter().all(|w| {
            w.as_symbol() == Some(system::E)
                || (w.has_head(system::Power)
                    && w.args().first().and_then(Expr::as_symbol) == Some(system::E))
        });
        if !powers_of_e {
            return Ok(None);
        }
        let k = c.im();
        let unit = Expr::number(
            Number::complex(Number::ZERO, Number::from(k.signum().expect("real"))).expect("±I"),
        );
        let magnitude = Expr::normal(
            system::Times,
            [Expr::number(if k.is_negative() { -k } else { k }), others()],
        );
        let log_unit = number(unit.as_number().expect("a number")).expect("a value");
        return Ok(Some(plus(log_unit, log(magnitude))));
    }
    Ok(None)
}

/// `Log[c]` for -1 and `±I`.
fn unit_log(c: &Number) -> Option<Expr> {
    let unit = if c.is_complex() {
        c.re().is_zero() && c.im().abs().ok().flatten().is_some_and(|a| a.is_one())
    } else {
        c.is_negative() && c.abs().ok().flatten().is_some_and(|a| a.is_one())
    };
    unit.then(|| number(c)).flatten()
}

/// `Log[b, z]` when it is a rational number or 1, as in Mathematica;
/// `Err` for `Log[b, b]` with a logarithm 0 or infinite, which is
/// indeterminate: `Log[1, 1]`.
pub(super) fn base(
    ev: &mut Evaluator<'_>,
    b: &Expr,
    z: &Expr,
) -> eval::Result<Result<Option<Expr>, Indeterminate>> {
    if b == z {
        let zero_or_one = b
            .as_number()
            .is_some_and(|n| n.is_exact() && (n.is_zero() || n.is_one()));
        if zero_or_one || b.has_head(system::DirectedInfinity) {
            return Ok(Err(Indeterminate));
        }
        return Ok(Ok(Some(Expr::number(1))));
    }
    if let (Some((gb, eb)), Some((gz, ez))) = (rational_base(b), primitive(z))
        && gb == gz
        && !eb.is_zero()
    {
        let r = ez.checked_div(&eb).expect("eb is not 0");
        return Ok(Ok(Some(Expr::number(Number::from(r)))));
    }
    // z = b^r for a positive numeric b: Log[Pi, Pi^2] == 2.
    if let [c, r] = z.args()
        && z.has_head(system::Power)
        && c == b
        && r.as_number().and_then(rational).is_some()
        && machine_sign(ev, b)? == Some(core::cmp::Ordering::Greater)
    {
        return Ok(Ok(Some(r.clone())));
    }
    Ok(Ok(None))
}

/// `Log[b, z]` has no value.
pub(super) struct Indeterminate;

/// `b` as `g^e` for a positive rational `b` other than 1, `g` not a
/// perfect power and above 1.
fn rational_base(b: &Expr) -> Option<(Rational, Rational)> {
    primitive_rational(&rational(b.as_number()?)?)
}

/// `z` as `g^e`, `g` a positive rational not a perfect power and above 1,
/// `e` rational: for a positive rational `z` other than 1, and for a
/// rational power of one.
fn primitive(z: &Expr) -> Option<(Rational, Rational)> {
    if let Some(q) = z.as_number().and_then(rational) {
        return primitive_rational(&q);
    }
    let [c, s] = z.args() else {
        return None;
    };
    if !z.has_head(system::Power) {
        return None;
    }
    let (g, e) = primitive_rational(&rational(c.as_number()?)?)?;
    let s = rational(s.as_number()?)?;
    Some((g, &e * &s))
}

/// The positive rational `q`, other than 1, as `g^e` with `g > 1` not a
/// perfect power and an integer `e`: `8/27` is `(3/2)^(-3)`.
fn primitive_rational(q: &Rational) -> Option<(Rational, Rational)> {
    if q.is_negative() || q.is_zero() || q.is_one() {
        return None;
    }
    let (a, i) = q.numer().perfect_power();
    let (c, j) = q.denom().perfect_power();
    // 1 is any power: 1/8 is 2^(-3).
    let k = match (q.numer().is_one(), q.denom().is_one()) {
        (true, _) => j,
        (_, true) => i,
        _ => gcd(i, j),
    };
    let numer = a.pow(i / k).ok()?;
    let denom = c.pow(j / k).ok()?;
    let g = Rational::new(numer, denom).ok()?;
    let k = Rational::from(Integer::from(k));
    Some(if g < Rational::from(Integer::from(1)) {
        (g.recip().ok()?, -k)
    } else {
        (g, k)
    })
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// An integer or a fraction as a rational.
pub(super) fn rational(n: &Number) -> Option<Rational> {
    match n.as_integer() {
        Some(i) => Some(Rational::from(i.clone())),
        None => n.as_rational().cloned(),
    }
}

fn log(x: Expr) -> Expr {
    Expr::normal(system::Log, [x])
}

fn plus(a: Expr, b: Expr) -> Expr {
    Expr::normal(system::Plus, [a, b])
}

fn minus(x: Expr) -> Expr {
    Expr::normal(system::Times, [Expr::number(-1), x])
}

/// `I Pi`.
fn i_pi() -> Expr {
    Expr::normal(
        system::Times,
        [Expr::number(Number::i()), Expr::symbol(system::Pi)],
    )
}
