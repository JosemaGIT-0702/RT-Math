// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Expand` (RFC 0007, step 8d), as in Mathematica (checked against
//! Mathematica 15):
//!
//! - products and positive integer powers of sums are multiplied out, in
//!   the terms of sums and the factors of products at any depth:
//!   `Expand[a (b + c (d + e))]` is `a b + a c d + a c e`;
//! - a positive rational power keeps its fractional part as a factor:
//!   `Expand[(a + b)^(5/2)]` is `a^2 Sqrt[a + b] + 2 a b Sqrt[a + b] +
//!   b^2 Sqrt[a + b]`;
//! - denominators, negative and symbolic powers and the arguments of other
//!   functions stay as they are: `Expand[(a + b)/(c + d)]` is
//!   `a/(c + d) + b/(c + d)`, `Expand[f[(a + b)^2]]` is itself;
//! - lists, rules, equations, inequalities and logical operators have each
//!   argument expanded: `Expand[x == (a + b)^2]`;
//! - `Expand[e, pattern]` leaves alone the parts free of `pattern`:
//!   `Expand[(a + b)^2 (c + d)^2, c]` is `(a + b)^2 c^2 + 2 (a + b)^2 c d +
//!   (a + b)^2 d^2`.
//!
//! The options `Modulus` and `Trig` take only their default values, 0 and
//! `False`, for now; other values give ``General::unavail``. A result
//! whose estimated size is larger than `$MaxResultSize` gives
//! ``General::maxsize`` before it is computed (RFC 0007, "Resource
//! limits"): the number of terms of a power of a sum or of a product of
//! sums is known before they are multiplied out.

use rtm_core::Attribute::Protected;
use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_num::{Integer, Number};
use rtm_pattern::Pattern;

use super::options::{is_option, options};
use super::{Builtin, Outcome};
use crate::eval::{self, Evaluator};
use crate::failure::{Failure, argument_range, pattern_failure};

#[cfg(test)]
mod tests;

pub(super) const BUILTINS: &[Builtin] = &[Builtin {
    symbol: system::Expand,
    attributes: &[Protected],
    messages: &[],
    function: Some(expand),
    value: None,
}];

/// The heads whose arguments `Expand` expands one by one.
const THREADED: &[SymbolId] = &[
    system::List,
    system::Rule,
    system::Equal,
    system::Unequal,
    system::Less,
    system::LessEqual,
    system::Greater,
    system::GreaterEqual,
    system::Inequality,
    system::And,
    system::Or,
    system::Not,
    system::Xor,
    system::Nand,
    system::Nor,
    system::Implies,
];

/// The estimated size of an expression node, in bytes.
const NODE_BYTES: f64 = 32.0;

/// `Expand[e]`, `Expand[e, pattern]`, with options.
fn expand(ev: &mut Evaluator<'_>, e: &Expr) -> eval::Result<Outcome> {
    let args = e.args();
    let Some(x) = args.first() else {
        return Ok(argument_range(system::Expand, 0, 1, 2).into());
    };
    let positional = if args.len() >= 2 && !is_option(&args[1]) {
        2
    } else {
        1
    };
    let names = [system::Modulus, system::Trig];
    let [modulus, trig] = match options(system::Expand, e, &args[positional..], positional, names) {
        Ok(values) => values,
        Err(failure) => return Ok(failure.into()),
    };
    if let Some(m) = modulus
        && !m.as_number().is_some_and(|n| n.is_zero() && n.is_exact())
    {
        return Ok(unavailable(system::Modulus, m).into());
    }
    if let Some(t) = trig
        && !t.is_symbol(system::False)
    {
        return Ok(unavailable(system::Trig, t).into());
    }
    let pattern = match args.get(1).filter(|_| positional == 2) {
        Some(p) => match Pattern::guarded(p, &ev.room()) {
            Ok(pattern) => Some(pattern),
            Err(error) => return Ok(pattern_failure(&error).into()),
        },
        None => None,
    };
    let expander = Expander {
        pattern: pattern.as_ref(),
        call: e,
    };
    match expander.thread(ev, x) {
        Ok(value) => Ok(Outcome::Value(value)),
        Err(Halt::Failed(failure)) => Ok(failure.into()),
        Err(Halt::Stop(stop)) => Err(stop),
    }
}

/// An option value that is not available yet: `Modulus -> 2`.
fn unavailable(name: SymbolId, value: Expr) -> Failure {
    let rule = Expr::normal(system::Rule, [Expr::symbol(name), value]);
    Failure::new(system::General, "unavail", [rule])
}

/// Why an expansion stopped: the evaluator stopped, or the result would be
/// too large.
enum Halt {
    Stop(eval::Stop),
    Failed(Failure),
}

impl From<eval::Stop> for Halt {
    fn from(stop: eval::Stop) -> Halt {
        Halt::Stop(stop)
    }
}

type Result<T> = core::result::Result<T, Halt>;

struct Expander<'a> {
    /// The parts free of this pattern stay as they are.
    pattern: Option<&'a Pattern>,
    /// The `Expand` call, for messages.
    call: &'a Expr,
}

impl Expander<'_> {
    /// `e` expanded, the arguments of threaded heads one by one.
    fn thread(&self, ev: &mut Evaluator<'_>, e: &Expr) -> Result<Expr> {
        ev.check_stack()?;
        if let ExprKind::Normal { head, args } = e.kind()
            && head.as_symbol().is_some_and(|h| THREADED.contains(&h))
        {
            let args = args
                .iter()
                .map(|a| self.thread(ev, a))
                .collect::<Result<Vec<_>>>()?;
            return Ok(Expr::normal(head.clone(), args));
        }
        Ok(sum(self.terms(ev, e)?))
    }

    /// The terms of `e` expanded, evaluated, like terms collected; none
    /// for 0.
    fn terms(&self, ev: &mut Evaluator<'_>, e: &Expr) -> Result<Vec<Expr>> {
        ev.check_stack()?;
        ev.check_abort()?;
        let ExprKind::Normal { head, args } = e.kind() else {
            return Ok(vec![e.clone()]);
        };
        if self.free(ev, e)? {
            return Ok(vec![e.clone()]);
        }
        match (head.as_symbol(), args) {
            (Some(system::Plus), _) => {
                let mut all = Vec::with_capacity(args.len());
                for a in args {
                    all.extend(self.terms(ev, a)?);
                }
                collect(ev, all)
            }
            (Some(system::Times), _) => {
                let mut product = vec![Expr::from(1)];
                for a in args {
                    let factor = self.terms(ev, a)?;
                    product = self.product(ev, &product, &factor)?;
                }
                Ok(product)
            }
            (Some(system::Power), [base, n]) => self.power_terms(ev, e, base, n),
            _ => Ok(vec![e.clone()]),
        }
    }

    /// The terms of `e = base^n` expanded: for a positive integer `n`, or
    /// a positive rational one, whose fractional part stays as a factor.
    fn power_terms(
        &self,
        ev: &mut Evaluator<'_>,
        e: &Expr,
        base: &Expr,
        n: &Expr,
    ) -> Result<Vec<Expr>> {
        let Some(n) = n
            .as_number()
            .filter(|n| n.is_exact() && !n.is_complex() && n.is_positive())
        else {
            return Ok(vec![e.clone()]);
        };
        let (whole, fraction) = match n.as_rational() {
            None => (n.as_integer().expect("an integer").clone(), None),
            Some(q) => {
                let whole = q.floor();
                if whole.is_zero() {
                    return Ok(vec![e.clone()]);
                }
                let rest = n
                    .checked_sub(&Number::from(whole.clone()))
                    .expect("exact subtraction");
                (whole, Some(rest))
            }
        };
        let Some(whole) = whole.to_u64() else {
            return Err(self.too_large(ev));
        };
        let terms = self.terms(ev, base)?;
        let power = self.power(ev, &terms, whole)?;
        match fraction {
            None => Ok(power),
            Some(rest) => {
                let root = Expr::normal(system::Power, [base.clone(), Expr::number(rest)]);
                let root = ev.evaluate_nested(&root)?;
                self.product(ev, &power, &[root])
            }
        }
    }

    /// Whether `e` stays as it is: it is free of the pattern.
    fn free(&self, ev: &mut Evaluator<'_>, e: &Expr) -> Result<bool> {
        let Some(pattern) = self.pattern else {
            return Ok(false);
        };
        let mut todo = vec![e];
        while let Some(x) = todo.pop() {
            let matched = match pattern.literal() {
                Some(literal) => literal == x,
                None => ev.matches(pattern, x)?,
            };
            if matched {
                return Ok(false);
            }
            match x.kind() {
                ExprKind::Normal { head, args } => {
                    todo.push(head);
                    todo.extend(args);
                }
                ExprKind::Association(a) => todo.extend(a.rules()),
                _ => {}
            }
        }
        Ok(true)
    }

    /// The terms of the product of two sums, given by their terms.
    fn product(&self, ev: &mut Evaluator<'_>, a: &[Expr], b: &[Expr]) -> Result<Vec<Expr>> {
        if is_one(a) {
            return Ok(b.to_vec());
        }
        if is_one(b) {
            return Ok(a.to_vec());
        }
        let count = a.len() as f64 * b.len() as f64;
        let (a_size, b_size) = (Size::average(a), Size::average(b));
        let term = Size {
            bytes: a_size.bytes + b_size.bytes,
            bits: a_size.bits + b_size.bits,
        };
        self.check(ev, count, term.total())?;
        let mut terms = Vec::with_capacity(a.len() * b.len());
        for x in a {
            for y in b {
                terms.push(Expr::normal(system::Times, [x.clone(), y.clone()]));
            }
        }
        collect(ev, terms)
    }

    /// The terms of the `n`th power of a sum, given by its terms: the
    /// multinomial expansion.
    fn power(&self, ev: &mut Evaluator<'_>, terms: &[Expr], n: u64) -> Result<Vec<Expr>> {
        let m = terms.len();
        match terms {
            [] => return Ok(Vec::new()),
            [single] => {
                let power = Expr::normal(
                    system::Power,
                    [single.clone(), Expr::from(Integer::from(n))],
                );
                return Ok(split(ev.evaluate_nested(&power)?));
            }
            _ => {}
        }
        // A term: at most `min(n, m)` factors, and a coefficient of at
        // most `n log2(m)` bits times the `n`th power of the terms'.
        let size = Size::average(terms);
        let factors = n.min(m as u64) as f64;
        let bytes = factors * size.bytes;
        let bits = n as f64 * ((m as f64).log2() + size.bits);
        self.check(ev, compositions(n, m), bytes + bits / 8.0)?;
        let factorials = factorials(n);
        let mut exponents = vec![0; m];
        exponents[0] = n as usize;
        let mut out = Vec::new();
        loop {
            ev.check_abort()?;
            let mut coefficient = factorials[n as usize].clone();
            let mut factors = Vec::with_capacity(m + 1);
            for (t, &k) in terms.iter().zip(&exponents) {
                if k == 0 {
                    continue;
                }
                coefficient = coefficient
                    .checked_div(&factorials[k])
                    .expect("exact division");
                factors.push(match k {
                    1 => t.clone(),
                    _ => Expr::normal(
                        system::Power,
                        [t.clone(), Expr::from(Integer::from(k as u64))],
                    ),
                });
            }
            factors.insert(0, Expr::number(coefficient));
            out.push(Expr::normal(system::Times, factors));
            // The next exponents, in reverse lexicographic order.
            if exponents[m - 1] == n as usize {
                break;
            }
            let i = (0..m - 1)
                .rev()
                .find(|&i| exponents[i] > 0)
                .expect("a nonzero exponent before the last");
            let last = exponents[m - 1];
            exponents[m - 1] = 0;
            exponents[i] -= 1;
            exponents[i + 1] = last + 1;
        }
        collect(ev, out)
    }

    /// A `General::maxsize` failure unless `count` terms of `bytes` each
    /// fit in `$MaxResultSize`.
    fn check(&self, ev: &Evaluator<'_>, count: f64, bytes: f64) -> Result<()> {
        if count * bytes > ev.session.settings.max_result_size as f64 {
            return Err(self.too_large(ev));
        }
        Ok(())
    }

    fn too_large(&self, ev: &Evaluator<'_>) -> Halt {
        let limit = Integer::from(ev.session.settings.max_result_size);
        let params = [self.call.clone(), Expr::number(limit)];
        Halt::Failed(Failure::new(system::General, "maxsize", params))
    }
}

/// The sum of `terms`, unevaluated.
fn sum(mut terms: Vec<Expr>) -> Expr {
    match terms.len() {
        0 => Expr::from(0),
        1 => terms.pop().expect("one term"),
        _ => Expr::normal(system::Plus, terms),
    }
}

/// `terms` added: evaluated, like terms collected.
fn collect(ev: &mut Evaluator<'_>, terms: Vec<Expr>) -> Result<Vec<Expr>> {
    let e = match terms.len() {
        0 => return Ok(terms),
        1 => terms.into_iter().next().expect("one term"),
        _ => Expr::normal(system::Plus, terms),
    };
    Ok(split(ev.evaluate_nested(&e)?))
}

/// The terms of an evaluated expression: none for an exact 0.
fn split(e: Expr) -> Vec<Expr> {
    if e.has_head(system::Plus) {
        return e.args().to_vec();
    }
    if e.as_number().is_some_and(|n| n.is_zero() && n.is_exact()) {
        return Vec::new();
    }
    vec![e]
}

/// Whether `terms` is the sum 1.
fn is_one(terms: &[Expr]) -> bool {
    matches!(terms, [t] if t.as_number().is_some_and(|n| n.is_one() && n.is_exact()))
}

/// The number of terms of the `n`th power of a sum of `m` terms, at most:
/// the binomial `(n + m - 1, m - 1)`, as a float.
fn compositions(n: u64, m: usize) -> f64 {
    let mut count = 1.0;
    for i in 1..m {
        count = count * (n as f64 + i as f64) / i as f64;
    }
    count
}

/// `0!` to `n!`.
fn factorials(n: u64) -> Vec<Number> {
    let mut out = Vec::with_capacity(n as usize + 1);
    let mut f = Number::from(1);
    out.push(f.clone());
    for i in 1..=n {
        f = f.checked_mul(&Number::from(i)).expect("an exact product");
        out.push(f.clone());
    }
    out
}

/// The estimated size of an expression: bytes for its nodes and bits for
/// its numbers.
#[derive(Clone, Copy)]
struct Size {
    bytes: f64,
    bits: f64,
}

impl Size {
    fn of(e: &Expr) -> Size {
        let mut size = Size {
            bytes: 0.0,
            bits: 0.0,
        };
        let mut todo = vec![e];
        while let Some(x) = todo.pop() {
            size.bytes += NODE_BYTES;
            match x.kind() {
                ExprKind::Number(n) => size.bits += bits(n),
                ExprKind::Normal { head, args } => {
                    todo.push(head);
                    todo.extend(args);
                }
                _ => {}
            }
        }
        size
    }

    /// The average size of `terms`.
    fn average(terms: &[Expr]) -> Size {
        let mut total = Size {
            bytes: 0.0,
            bits: 0.0,
        };
        for t in terms {
            let size = Size::of(t);
            total.bytes += size.bytes;
            total.bits += size.bits;
        }
        let n = terms.len().max(1) as f64;
        Size {
            bytes: total.bytes / n,
            bits: total.bits / n,
        }
    }

    fn total(self) -> f64 {
        self.bytes + self.bits / 8.0
    }
}

/// The bits of an exact number's numerator and denominator, or of its
/// parts; 64 for an inexact one.
fn bits(n: &Number) -> f64 {
    if n.is_complex() {
        return bits(&n.re()) + bits(&n.im());
    }
    if let Some(i) = n.as_integer() {
        return i.bit_len() as f64;
    }
    if let Some(q) = n.as_rational() {
        return (q.numer().bit_len() + q.denom().bit_len()) as f64;
    }
    64.0
}
