// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Products of powers of numbers (RFC 0007, "Numbers and arithmetic"), as
//! Mathematica writes them (checked against Mathematica 15).
//!
//! `Times` hands over its number in front and its factors `b^x` with a
//! number `b`. The first of these rules that changes them applies, and
//! evaluation takes the product again:
//!
//! 1. an inexact number in front takes in the powers that are numbers,
//!    each on its own: `2. Sqrt[2]` is `2.8284271247461903`;
//! 2. powers of the same base add their exponents: `2^x Sqrt[2]` is
//!    `2^(1/2 + x)`, `I I^x` is `I^(1 + x)`;
//! 3. powers with the same exponent, or opposite ones, multiply their bases
//!    when one of them is positive: `Sqrt[2] Sqrt[3]` is `Sqrt[6]`,
//!    `3^x / 2^x` is `(3/2)^x`, `(-1)^x 2^x` is `(-2)^x`; but
//!    `(-2)^(1/3) (-3)^(1/3)` stays, `6^(1/3)` being another number;
//! 4. an imaginary number in front goes into a power of -1, `I` being
//!    `(-1)^(1/2)`: `I (-1)^(1/3)` is `(-1)^(5/6)`;
//! 5. two factors whose real or imaginary bases have a common factor (the
//!    number in front being one, to the power 1) are written over a
//!    coprime base of their numerators and denominators: `6 4^x` is
//!    `3 2^(1 + 2 x)` but `12 4^x` is `3 4^(1 + x)`, `72^x 2^y` is
//!    `2^(3 x + y) 9^x`, `(1/2) Sqrt[6]` is `Sqrt[3/2]`,
//!    `Sqrt[6] 2^(1/3)` is `2^(5/6) Sqrt[3]`. Rational exponents end in
//!    the form `Power` gives a root (`power/roots.rs`): integer parts in
//!    front, one power for each absolute value of the rest. The part of a
//!    base the other factor does not share keeps its sign or `I`:
//!    `2 (-6)^x` is `(-3)^x 2^(1 + x)`, `2 (-2)^x` is `(-1)^x 2^(1 + x)`,
//!    `(2 I)^x 2^y` is `I^x 2^(x + y)`. Signs are shared only by bases of
//!    numerator -1: `(-1)^(1/3) (-1/2)^(1/3)` is `(-1)^(2/3)/2^(1/3)`,
//!    but `(-1)^(1/3) (-2)^(1/3)` stays. One pair at a time:
//!    `2 (-2)^(1/3) (-1)^(1/3)` stays too.

use rtm_core::{Expr, system};
use rtm_num::{Integer, NumError, Number, Precision, Rational, Real};

use super::power::roots::{Form, rational};
use super::same_factors;
use crate::eval::{self, Evaluator};

/// The number in front and the powers of numbers of a product.
pub(super) struct Product {
    pub(super) coefficient: Option<Number>,
    pub(super) powers: Vec<Expr>,
}

/// The product of `coefficient` and `powers`, factors `b^x` with a number
/// `b`, when a rule changes it.
pub(super) fn combine(
    ev: &mut Evaluator<'_>,
    coefficient: Option<&Number>,
    powers: &[&Expr],
) -> eval::Result<Result<Option<Product>, NumError>> {
    let numbered = match coefficient {
        Some(c) if !c.is_exact() => numbered(c, powers),
        _ => Ok(None),
    };
    if !matches!(numbered, Ok(None)) {
        return Ok(numbered);
    }
    if let Some(product) = same_base(ev, coefficient, powers)? {
        return Ok(Ok(Some(product)));
    }
    if let Some(product) = same_exponent(coefficient, powers) {
        return Ok(Ok(Some(product)));
    }
    if let Some(product) = imaginary_unit(coefficient, powers) {
        return Ok(Ok(Some(product)));
    }
    Ok(Ok(common_factors(coefficient, powers)))
}

/// The base and exponent of a factor `b^x`.
fn parts(f: &Expr) -> (&Number, &Expr) {
    match f.args() {
        [b, x] => (b.as_number().expect("a power of a number"), x),
        _ => unreachable!("a power: {f:?}"),
    }
}

fn power(b: Expr, x: Expr) -> Expr {
    Expr::normal(system::Power, [b, x])
}

/// Rule 1: an inexact `c` in front takes in the powers that are numbers at
/// its precision.
fn numbered(c: &Number, powers: &[&Expr]) -> Result<Option<Product>, NumError> {
    let precision = precision(c);
    let mut coefficient = c.clone();
    let mut rest: Vec<Expr> = Vec::with_capacity(powers.len());
    for f in powers {
        let (b, x) = parts(f);
        let value = match x.as_number() {
            Some(n) if b.is_exact() && n.is_exact() => inexact(b, precision)?.pow(n)?,
            _ => None,
        };
        match value {
            Some(v) => coefficient = coefficient.checked_mul(&v)?,
            None => rest.push((*f).clone()),
        }
    }
    Ok((rest.len() < powers.len()).then_some(Product {
        coefficient: Some(coefficient),
        powers: rest,
    }))
}

/// The precision of an inexact number.
fn precision(c: &Number) -> Precision {
    let re = c.re();
    match re.as_real() {
        Some(r) => r.precision(),
        None => c.im().as_real().expect("an inexact part").precision(),
    }
}

/// The exact number `b` at `precision`.
fn inexact(b: &Number, precision: Precision) -> Result<Number, NumError> {
    let real = |x: &Number| Number::from(Real::from_rational(&rational(x), precision));
    if b.is_complex() {
        Number::complex(real(&b.re()), real(&b.im()))
    } else {
        Ok(real(b))
    }
}

/// Rule 2: powers of the same base, or of the complex number in front,
/// add their exponents.
fn same_base(
    ev: &mut Evaluator<'_>,
    coefficient: Option<&Number>,
    powers: &[&Expr],
) -> eval::Result<Option<Product>> {
    let mut used = vec![false; powers.len()];
    let mut out: Vec<Expr> = Vec::with_capacity(powers.len());
    let mut coefficient = coefficient.cloned();
    let mut merged = false;
    for i in 0..powers.len() {
        if used[i] {
            continue;
        }
        let (b, x) = parts(powers[i]);
        let mut exponents = vec![x.clone()];
        for j in i + 1..powers.len() {
            if !used[j] && parts(powers[j]).0 == b {
                used[j] = true;
                exponents.push(parts(powers[j]).1.clone());
            }
        }
        // `I I^x` is `I^(1 + x)`: a complex number in front is a power.
        if let Some(c) = &coefficient
            && c.is_exact()
            && c.is_complex()
            && c == b
        {
            exponents.push(Expr::number(1));
            coefficient = None;
        }
        if exponents.len() == 1 {
            out.push(powers[i].clone());
            continue;
        }
        merged = true;
        let exponent = ev.evaluate_nested(&Expr::normal(system::Plus, exponents))?;
        out.push(power(Expr::number(b.clone()), exponent));
    }
    Ok(merged.then_some(Product {
        coefficient,
        powers: out,
    }))
}

/// An exponent up to its sign: `-x`, `-2 x` and `-1/2` are `x`, `2 x` and
/// `1/2` with the sign -1.
fn magnitude(x: &Expr) -> (Expr, bool) {
    if let Some(n) = x.as_number() {
        if !n.is_complex() && n.is_negative() {
            return (Expr::number(-n.clone()), false);
        }
        return (x.clone(), true);
    }
    if x.has_head(system::Times)
        && let [first, rest @ ..] = x.args()
        && let Some(c) = first.as_number()
        && !c.is_complex()
        && c.is_negative()
    {
        let c = -c.clone();
        let magnitude = match rest {
            [only] if c.is_one() && c.is_exact() => only.clone(),
            _ if c.is_one() && c.is_exact() => Expr::normal(system::Times, rest.iter().cloned()),
            _ => Expr::normal(
                system::Times,
                [Expr::number(c)].into_iter().chain(rest.iter().cloned()),
            ),
        };
        return (magnitude, false);
    }
    (x.clone(), true)
}

fn is_positive_real(b: &Number) -> bool {
    !b.is_complex() && b.is_positive()
}

/// Rule 3: powers with the same exponent up to its sign, one of whose
/// bases is positive, multiply their bases: all the positive bases, and
/// the first other one, whose exponent the product takes (`b^r` and
/// `(1/b)^r` differ for a negative `b`).
fn same_exponent(coefficient: Option<&Number>, powers: &[&Expr]) -> Option<Product> {
    let magnitudes: Vec<(Expr, bool)> = powers.iter().map(|f| magnitude(parts(f).1)).collect();
    for i in 0..powers.len() {
        let members: Vec<usize> = (i..powers.len())
            .filter(|&j| magnitudes[j].0 == magnitudes[i].0)
            .collect();
        if members.len() < 2 || members.first() != Some(&i) {
            continue;
        }
        let positive: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&j| is_positive_real(parts(powers[j]).0))
            .collect();
        if positive.is_empty() {
            continue;
        }
        let other = members.iter().copied().find(|j| !positive.contains(j));
        let joined: Vec<usize> = positive.iter().copied().chain(other).collect();
        if joined.len() < 2 {
            continue;
        }
        // The exponent: the other base's, else a positive one's.
        let reference = other
            .or_else(|| positive.iter().copied().find(|&j| magnitudes[j].1))
            .unwrap_or(positive[0]);
        let sign = magnitudes[reference].1;
        let mut base = Number::ONE;
        for &j in &joined {
            let b = parts(powers[j]).0;
            base = if magnitudes[j].1 == sign {
                base.checked_mul(b).ok()?
            } else {
                base.checked_div(b).ok()?
            };
        }
        let mut out: Vec<Expr> = (0..powers.len())
            .filter(|j| !joined.contains(j))
            .map(|j| powers[j].clone())
            .collect();
        out.push(power(
            Expr::number(base),
            parts(powers[reference]).1.clone(),
        ));
        return Some(Product {
            coefficient: coefficient.cloned(),
            powers: out,
        });
    }
    None
}

/// Rule 4: `k I (-1)^r` is `k (-1)^(r + 1/2)` for a rational `r`.
fn imaginary_unit(coefficient: Option<&Number>, powers: &[&Expr]) -> Option<Product> {
    let c = coefficient?;
    if !(c.is_exact() && c.is_complex() && c.re().is_zero()) {
        return None;
    }
    let i = powers.iter().position(|f| {
        let (b, x) = parts(f);
        *b == Number::MINUS_ONE && x.as_number().is_some_and(|n| n.as_rational().is_some())
    })?;
    let r = parts(powers[i]).1.as_number().expect("a rational");
    let half = Number::ONE.checked_div(&Number::from(2)).expect("1/2");
    let mut out: Vec<Expr> = powers.iter().map(|f| (*f).clone()).collect();
    out[i] = power(
        Expr::number(Number::MINUS_ONE),
        Expr::number(r.checked_add(&half).expect("exact")),
    );
    Some(Product {
        coefficient: Some(c.im()),
        powers: out,
    })
}

/// A real or imaginary base, or the number in front, for rule 5: `unit`
/// (1, -1, `I` or `-I`) times the positive rational `size`.
struct Entry<'e> {
    /// The factor; `None` for the number in front, whose own unit stays
    /// out of the rule.
    factor: Option<&'e Expr>,
    unit: Number,
    /// `unit` as a power of -1.
    turn: Rational,
    size: Rational,
    exponent: Exponent<'e>,
}

enum Exponent<'e> {
    Rational(Rational),
    Other(&'e Expr),
}

impl<'e> Entry<'e> {
    fn of(f: &'e Expr) -> Option<Entry<'e>> {
        let (b, x) = parts(f);
        if !b.is_exact() {
            return None;
        }
        let exponent = match x.as_number() {
            Some(n) => Exponent::Rational(rational_exponent(n)?),
            None => Exponent::Other(x),
        };
        let (unit, turn, size) = if !b.is_complex() {
            let size = rational(b);
            if size.is_negative() {
                (Number::MINUS_ONE, Rational::ONE, size.abs())
            } else {
                (Number::ONE, Rational::ZERO, size)
            }
        } else if b.re().is_zero() {
            let im = rational(&b.im());
            let half = Rational::new(Integer::from(im.signum()), Integer::from(2)).expect("2 > 0");
            let unit = if im.is_negative() {
                -Number::i()
            } else {
                Number::i()
            };
            (unit, half, im.abs())
        } else {
            return None;
        };
        Some(Entry {
            factor: Some(f),
            unit,
            turn,
            size,
            exponent,
        })
    }

    /// Whether `self` and `other` have a common factor, or are both signs
    /// of numerator -1.
    fn shares(&self, other: &Entry<'_>) -> bool {
        let common = |a: &Integer, b: &Integer| !a.gcd(b).is_one();
        let (a, b) = (&self.size, &other.size);
        common(a.numer(), b.numer())
            || common(a.numer(), b.denom())
            || common(a.denom(), b.numer())
            || common(a.denom(), b.denom())
            || shared_sign(self, other)
    }
}

fn shared_sign(a: &Entry<'_>, b: &Entry<'_>) -> bool {
    a.factor.is_some()
        && b.factor.is_some()
        && a.turn.is_one()
        && b.turn.is_one()
        && a.size.numer().is_one()
        && b.size.numer().is_one()
}

/// An exact real exponent as a rational.
fn rational_exponent(n: &Number) -> Option<Rational> {
    (n.is_exact() && !n.is_complex()).then(|| rational(n))
}

/// The number in front as its content, a positive rational, times the
/// rest: `-6` is 6 times -1, `2/5 - I/5` is `1/5` times `2 - I`.
fn content(c: &Number) -> (Rational, Number) {
    let (re, im) = (rational(&c.re()), rational(&c.im()));
    let d = re.denom().lcm(im.denom());
    let a = re.numer() * &d.div_floor(re.denom()).expect("d > 0");
    let b = im.numer() * &d.div_floor(im.denom()).expect("d > 0");
    let g = a.gcd(&b);
    let part = |x: &Integer| Number::from(x.div_floor(&g).expect("g > 0"));
    let rest = Number::complex(part(&a), part(&b)).expect("exact parts");
    (Rational::new(g, d).expect("d > 0"), rest)
}

/// Rule 5, for the first pair of entries with a common factor that it
/// changes.
fn common_factors(coefficient: Option<&Number>, powers: &[&Expr]) -> Option<Product> {
    let mut entries: Vec<(Option<usize>, Entry<'_>)> = Vec::with_capacity(powers.len() + 1);
    let mut rest = Number::ONE;
    if let Some(c) = coefficient
        && c.is_exact()
        && !c.is_zero()
    {
        let (size, unit) = content(c);
        rest = unit;
        entries.push((
            None,
            Entry {
                factor: None,
                unit: Number::ONE,
                turn: Rational::ZERO,
                size,
                exponent: Exponent::Rational(Rational::ONE),
            },
        ));
    }
    entries.extend(
        powers
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some((Some(i), Entry::of(f)?))),
    );
    for i in 0..entries.len() {
        for j in i + 1..entries.len() {
            let (a, b) = (&entries[i].1, &entries[j].1);
            if !a.shares(b) {
                continue;
            }
            let (c, new) = pair(a, b);
            let old: Vec<Expr> = [a, b].iter().filter_map(|e| e.factor.cloned()).collect();
            let old_c = match a.factor {
                None => Number::from(a.size.clone()),
                Some(_) => Number::ONE,
            };
            if c == old_c && new.len() == old.len() && {
                let mut sorted = old;
                sorted.sort();
                same_factors(&new, &sorted)
            } {
                continue;
            }
            let front = match a.factor {
                None => rest.clone(),
                Some(_) => coefficient.cloned().unwrap_or(Number::ONE),
            };
            let skip = [entries[i].0, entries[j].0];
            let mut out: Vec<Expr> = (0..powers.len())
                .filter(|k| !skip.contains(&Some(*k)))
                .map(|k| powers[k].clone())
                .collect();
            out.extend(new);
            return Some(Product {
                coefficient: Some(front.checked_mul(&c).expect("exact")),
                powers: out,
            });
        }
    }
    None
}

/// `a b` over a coprime base of their numerators and denominators: the
/// number in front and the powers.
fn pair(a: &Entry<'_>, b: &Entry<'_>) -> (Number, Vec<Expr>) {
    let entries = [a, b];
    let base = coprime_base(
        entries
            .iter()
            .flat_map(|e| [e.size.numer().clone(), e.size.denom().clone()]),
    );
    let mut form = Form::default();
    let mut powers: Vec<Expr> = Vec::new();
    // What each symbolic power keeps of its base.
    let mut kept = [Number::ONE, Number::ONE];
    for p in &base {
        let k = entries.map(|e| valuation(&e.size, p));
        if !k[0].is_zero() && !k[1].is_zero() {
            let terms = entries
                .iter()
                .zip(&k)
                .map(|(e, k)| (k.clone(), &e.exponent));
            match sum(terms) {
                Ok(x) => form.atom(p, &x),
                Err(x) => powers.push(power(Expr::number(p.clone()), x)),
            }
            continue;
        }
        for (n, e) in entries.iter().enumerate() {
            if k[n].is_zero() {
                continue;
            }
            match &e.exponent {
                Exponent::Rational(r) => form.atom(p, &(&Rational::from(k[n].clone()) * r)),
                Exponent::Other(_) => {
                    let factor = Number::from(Rational::from(p.clone()))
                        .pow(&Number::from(k[n].clone()))
                        .expect("a power of a factor")
                        .expect("exact");
                    kept[n] = kept[n].checked_mul(&factor).expect("exact");
                }
            }
        }
    }
    if shared_sign(a, b) {
        let terms = entries.iter().map(|e| (Integer::ONE, &e.exponent));
        match sum(terms) {
            Ok(x) => form.unit(&x),
            Err(x) => powers.push(power(Expr::number(Number::MINUS_ONE), x)),
        }
    } else {
        for (n, e) in entries.iter().enumerate() {
            match &e.exponent {
                Exponent::Rational(r) => form.unit(&(&e.turn * r)),
                Exponent::Other(_) => kept[n] = kept[n].checked_mul(&e.unit).expect("exact"),
            }
        }
    }
    for (n, e) in entries.iter().enumerate() {
        if let Exponent::Other(x) = &e.exponent
            && !(kept[n].is_one() && !kept[n].is_complex())
        {
            powers.push(power(Expr::number(kept[n].clone()), (*x).clone()));
        }
    }
    let (c, mut out) = form.finish();
    out.extend(powers);
    (c, out)
}

/// `k1 x1 + k2 x2`: a rational, or else the sum to evaluate.
fn sum<'a, 'e: 'a>(
    terms: impl Iterator<Item = (Integer, &'a Exponent<'e>)>,
) -> Result<Rational, Expr> {
    let mut number = Rational::ZERO;
    let mut symbolic: Vec<Expr> = Vec::new();
    for (k, x) in terms {
        if k.is_zero() {
            continue;
        }
        match x {
            Exponent::Rational(r) => number = &number + &(&Rational::from(k) * r),
            Exponent::Other(x) if k.is_one() => symbolic.push((*x).clone()),
            Exponent::Other(x) => symbolic.push(Expr::normal(
                system::Times,
                [Expr::number(Number::from(k)), (*x).clone()],
            )),
        }
    }
    if symbolic.is_empty() {
        return Ok(number);
    }
    if !number.is_zero() {
        symbolic.insert(0, Expr::number(Number::from(number)));
    }
    Err(match symbolic.len() {
        1 => symbolic.pop().expect("one term"),
        _ => Expr::normal(system::Plus, symbolic),
    })
}

/// The exponent of `p` in `x`, a positive rational, for a `p > 1` coprime
/// to the other factors of `x`.
fn valuation(x: &Rational, p: &Integer) -> Integer {
    let count = |n: &Integer| {
        let mut n = n.clone();
        let mut k = 0u64;
        while n.rem_floor(p).expect("p > 1").is_zero() {
            n = n.div_floor(p).expect("p > 1");
            k += 1;
        }
        Integer::from(k)
    };
    &count(x.numer()) - &count(x.denom())
}

/// A coprime base of `numbers`, positive integers: pairwise coprime
/// integers `> 1` of which each of them is a product of powers.
fn coprime_base(numbers: impl Iterator<Item = Integer>) -> Vec<Integer> {
    let mut base: Vec<Integer> = numbers.filter(|n| !n.is_one()).collect();
    'refine: loop {
        for i in 0..base.len() {
            for j in i + 1..base.len() {
                let g = base[i].gcd(&base[j]);
                if g.is_one() {
                    continue;
                }
                let b = base.swap_remove(j);
                let a = base.swap_remove(i);
                for x in [
                    a.div_floor(&g).expect("g > 0"),
                    b.div_floor(&g).expect("g > 0"),
                    g,
                ] {
                    if !x.is_one() {
                        base.push(x);
                    }
                }
                continue 'refine;
            }
        }
        return base;
    }
}
