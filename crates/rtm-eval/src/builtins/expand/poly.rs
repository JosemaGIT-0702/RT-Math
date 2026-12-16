// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sums of monomials, multiplied without the evaluator: the fast path of
//! `Expand`.
//!
//! A monomial is an exact number times integer powers of plain bases
//! (`3 x^2 f[y]`). A plain base is a symbol, or a call whose head is a
//! symbol, outside ``System` `` and without up-values: then a product of
//! monomials evaluates to what multiplying the numbers and adding the
//! exponents gives, and a sum of them to what adding the numbers of like
//! monomials gives, as long as `Plus`, `Times` and `Power` have only their
//! built-in rules. The sums are then made as the evaluator would leave
//! them, in the canonical order, and marked evaluated: their own
//! evaluation would change nothing.
//!
//! Anything else (inexact numbers, powers of numbers, symbolic exponents,
//! other bases) gives `None`, and `Expand` takes the general way. So does
//! an abort, which `Expand` checks for before it does.

use core::hash::{BuildHasherDefault, Hasher};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rtm_core::{Attribute, Expr, ExprKind, system};
use rtm_num::{Integer, Number};

use crate::definitions::Place;
use crate::eval::Evaluator;

/// Monomials, each a coefficient and the exponents of the bases.
pub(super) struct Polynomials {
    /// The bases, each once.
    bases: Vec<Expr>,
    index: HashMap<Expr, usize, Fast>,
}

/// A monomial: a coefficient times the bases to their exponents, given
/// for every base (0 for those that are not factors).
struct Monomial {
    coefficient: Number,
    exponents: Vec<i64>,
}

/// Tests turn the fast path off to compare it with the general way.
#[cfg(test)]
pub(super) static OFF: AtomicBool = AtomicBool::new(false);

impl Polynomials {
    /// `None` when `Plus`, `Times` or `Power` have definitions of the
    /// session's own, or numbers up-values, which could change any
    /// product; or when `Plus` or `Times` lost `Flat` or `Orderless`.
    /// All of these need `Unprotect`.
    pub(super) fn new(ev: &Evaluator<'_>) -> Option<Polynomials> {
        #[cfg(test)]
        if OFF.load(Relaxed) {
            return None;
        }
        let symbols = &ev.session.symbols;
        let defined = [system::Plus, system::Times, system::Power]
            .iter()
            .any(|&f| symbols.has_rules(f, Place::Down) || symbols.has_rules(f, Place::Up))
            || [system::Integer, system::Rational, system::Complex]
                .iter()
                .any(|&f| symbols.has_rules(f, Place::Up));
        let flat = [system::Plus, system::Times].iter().all(|&f| {
            let a = symbols.attributes(f);
            a.contains(Attribute::Flat) && a.contains(Attribute::Orderless)
        });
        (!defined && flat).then(|| Polynomials {
            bases: Vec::new(),
            index: HashMap::default(),
        })
    }

    /// The sum of `terms`, each a sum of monomials, evaluated.
    pub(super) fn sum(&mut self, ev: &Evaluator<'_>, terms: &[Expr]) -> Option<Expr> {
        let sparse = self.read(ev, terms)?;
        let monomials = merge(self.dense(sparse).into_iter())?;
        Some(self.expr(ev, monomials))
    }

    /// The product of two sums of monomials, given by their terms,
    /// evaluated.
    pub(super) fn product(&mut self, ev: &Evaluator<'_>, a: &[Expr], b: &[Expr]) -> Option<Expr> {
        let (a, b) = (self.read(ev, a)?, self.read(ev, b)?);
        let (a, b) = (self.dense(a), self.dense(b));
        let mut products = Vec::with_capacity(a.len() * b.len());
        for x in &a {
            if stopped(ev) {
                return None;
            }
            for y in &b {
                products.push(Monomial {
                    coefficient: x.coefficient.checked_mul(&y.coefficient).ok()?,
                    exponents: add(&x.exponents, &y.exponents)?,
                });
            }
        }
        let monomials = merge(products.into_iter())?;
        Some(self.expr(ev, monomials))
    }

    /// The `n`th power of a sum of monomials, given by its terms,
    /// evaluated: the multinomial expansion.
    pub(super) fn power(&mut self, ev: &Evaluator<'_>, terms: &[Expr], n: u64) -> Option<Expr> {
        let sparse = self.read(ev, terms)?;
        let terms = self.dense(sparse);
        let m = terms.len();
        let n = usize::try_from(n).ok()?;
        if m < 2 {
            return None;
        }
        // The powers of each coefficient other than 1, and the
        // factorials.
        let mut powers: Vec<Option<Vec<Number>>> = Vec::with_capacity(m);
        for t in &terms {
            if t.coefficient.is_one() {
                powers.push(None);
                continue;
            }
            let mut p = Vec::with_capacity(n + 1);
            p.push(Number::ONE);
            for k in 1..=n {
                let next = p[k - 1].checked_mul(&t.coefficient).ok()?;
                p.push(next);
            }
            powers.push(Some(p));
        }
        let mut factorials = Vec::with_capacity(n + 1);
        factorials.push(Integer::from(1));
        for i in 1..=n {
            let next = &factorials[i - 1] * Integer::from(i as u64);
            factorials.push(next);
        }
        let width = self.bases.len();
        let mut out = Vec::new();
        let mut k = vec![0usize; m];
        k[0] = n;
        loop {
            // The multinomial coefficient n! / (k1! k2! ...), then the
            // coefficients' powers.
            let mut multinomial = factorials[n].clone();
            for &ki in &k {
                if ki > 1 {
                    multinomial = multinomial.div_floor(&factorials[ki]).ok()?;
                }
            }
            let mut coefficient = Number::from(multinomial);
            let mut exponents = vec![0i64; width];
            for (i, &ki) in k.iter().enumerate() {
                if ki == 0 {
                    continue;
                }
                if let Some(p) = &powers[i] {
                    coefficient = coefficient.checked_mul(&p[ki]).ok()?;
                }
                let ki = i64::try_from(ki).ok()?;
                for (e, &t) in exponents.iter_mut().zip(&terms[i].exponents) {
                    *e = e.checked_add(t.checked_mul(ki)?)?;
                }
            }
            out.push(Monomial {
                coefficient,
                exponents,
            });
            if out.len() % 1024 == 0 && stopped(ev) {
                return None;
            }
            // The next exponents, in reverse lexicographic order.
            if k[m - 1] == n {
                break;
            }
            let i = (0..m - 1).rev().find(|&i| k[i] > 0)?;
            let last = k[m - 1];
            k[m - 1] = 0;
            k[i] -= 1;
            k[i + 1] = last + 1;
        }
        let monomials = merge(out.into_iter())?;
        Some(self.expr(ev, monomials))
    }

    /// The monomials of `terms`, each a coefficient and its bases'
    /// indices and exponents.
    fn read(&mut self, ev: &Evaluator<'_>, terms: &[Expr]) -> Option<Vec<Sparse>> {
        terms.iter().map(|t| self.monomial(ev, t)).collect()
    }

    fn monomial(&mut self, ev: &Evaluator<'_>, t: &Expr) -> Option<Sparse> {
        if let Some(n) = t.as_number() {
            return n.is_exact().then(|| (n.clone(), Vec::new()));
        }
        let factors = if t.has_head(system::Times) {
            t.args()
        } else {
            core::slice::from_ref(t)
        };
        let mut coefficient = Number::ONE;
        let mut powers = Vec::with_capacity(factors.len());
        for f in factors {
            if let Some(n) = f.as_number() {
                if !n.is_exact() {
                    return None;
                }
                coefficient = coefficient.checked_mul(n).ok()?;
                continue;
            }
            let (base, exponent) = match f.args() {
                [b, k] if f.has_head(system::Power) => (b, k.as_number()?.as_integer()?.to_i64()?),
                _ => (f, 1),
            };
            powers.push((self.base(ev, base)?, exponent));
        }
        Some((coefficient, powers))
    }

    /// The index of the base `b`; `None` if it is not plain.
    fn base(&mut self, ev: &Evaluator<'_>, b: &Expr) -> Option<usize> {
        if let Some(&i) = self.index.get(b) {
            return Some(i);
        }
        if !plain(ev, b) {
            return None;
        }
        self.bases.push(b.clone());
        self.index.insert(b.clone(), self.bases.len() - 1);
        Some(self.bases.len() - 1)
    }

    /// `sparse` with an exponent for every base known so far.
    fn dense(&self, sparse: Vec<Sparse>) -> Vec<Monomial> {
        let width = self.bases.len();
        sparse
            .into_iter()
            .map(|(coefficient, powers)| {
                let mut exponents = vec![0; width];
                for (i, k) in powers {
                    exponents[i] += k;
                }
                Monomial {
                    coefficient,
                    exponents,
                }
            })
            .collect()
    }

    /// The sum of `monomials`, none 0 and no two alike, as the evaluator
    /// leaves it, marked evaluated.
    ///
    /// Its terms are sorted in the canonical order without comparing
    /// them as expressions: the few distinct coefficients, factors and
    /// heads are ranked in that order once, and each term becomes the
    /// ranks of what the order compares, in the order it compares them
    /// (kind, then head, then arguments; a shorter list first when one
    /// is a prefix of the other), so that comparing the ranks gives the
    /// same order.
    fn expr(&self, ev: &Evaluator<'_>, monomials: Vec<Monomial>) -> Expr {
        let stamp = ev.session.stamp;
        // Each distinct factor `base` or `base^k`, made once.
        let mut ids: HashMap<(usize, i64), u32, Fast> = HashMap::default();
        let mut factors: Vec<Expr> = Vec::new();
        let mut powers: Vec<(usize, i64)> = Vec::new();
        let mut of: Vec<u32> = Vec::new();
        let mut spans: Vec<(usize, usize)> = Vec::with_capacity(monomials.len());
        for m in &monomials {
            let start = of.len();
            for (b, &k) in m.exponents.iter().enumerate() {
                if k == 0 {
                    continue;
                }
                let id = *ids.entry((b, k)).or_insert_with(|| {
                    powers.push((b, k));
                    let base = self.bases[b].clone();
                    factors.push(if k == 1 {
                        base
                    } else {
                        let power =
                            Expr::normal(system::Power, [base, Expr::from(Integer::from(k))]);
                        power.mark_evaluated(stamp);
                        power
                    });
                    (factors.len() - 1) as u32
                });
                of.push(id);
            }
            spans.push((start, of.len()));
        }
        // The factors in the canonical order: a factor is a symbol base,
        // a call base, or `Power[base, k]`, so only the bases and heads
        // need comparing as expressions; each factor's key is then its
        // kind (1 a symbol, 2 a call), head, base and exponent.
        let base_rank = ranks(&self.bases, Expr::cmp);
        let mut heads: Vec<Expr> = vec![Expr::symbol(system::Times), Expr::symbol(system::Power)];
        let mut base_head: Vec<Option<usize>> = Vec::with_capacity(self.bases.len());
        for b in &self.bases {
            base_head.push(b.head().map(|h| match heads.iter().position(|x| x == h) {
                Some(i) => i,
                None => {
                    heads.push(h.clone());
                    heads.len() - 1
                }
            }));
        }
        let head_rank = ranks(&heads, Expr::cmp);
        let (times, power) = (head_rank[0], head_rank[1]);
        let factor_key: Vec<(u32, u32, u32, i64)> = powers
            .iter()
            .map(|&(b, k)| match (k, base_head[b]) {
                (1, None) => (1, 0, base_rank[b], 0),
                (1, Some(h)) => (2, head_rank[h], base_rank[b], 0),
                _ => (2, power, base_rank[b], k),
            })
            .collect();
        let factor_rank = ranks(&factor_key, Ord::cmp);
        // The coefficients that are written: all but a 1 before factors.
        let written = |i: usize| {
            let (start, end) = spans[i];
            !monomials[i].coefficient.is_one() || start == end
        };
        let numbered: Vec<usize> = (0..monomials.len()).filter(|&i| written(i)).collect();
        let numbers: Vec<&Number> = numbered
            .iter()
            .map(|&i| &monomials[i].coefficient)
            .collect();
        let number_rank = ranks(&numbers, |a, b| a.cmp(b));
        let mut coefficient_rank = vec![0u32; monomials.len()];
        for (&i, &r) in numbered.iter().zip(&number_rank) {
            coefficient_rank[i] = r;
        }
        let distinct_numbers = number_rank.iter().max().map_or(0, |&r| r + 1);
        // Each term's key: its kind (0 a number, 1 a symbol, 2 a call),
        // then for a call its head and arguments.
        let mut keys: Vec<u32> = Vec::new();
        let mut key_spans: Vec<(usize, usize)> = Vec::with_capacity(monomials.len());
        let mut sorted_factors: Vec<u32> = Vec::new();
        for (i, &(start, end)) in spans.iter().enumerate() {
            let begin = keys.len();
            let ids = &of[start..end];
            let coefficient = written(i);
            match (coefficient, ids) {
                (true, []) => keys.extend([0, coefficient_rank[i]]),
                (false, [f]) => {
                    let (kind, head, ..) = factor_key[*f as usize];
                    keys.extend([kind, head, factor_rank[*f as usize]]);
                }
                _ => {
                    keys.extend([2, times]);
                    if coefficient {
                        keys.push(coefficient_rank[i]);
                    }
                    sorted_factors.clear();
                    sorted_factors.extend(ids.iter().map(|&f| factor_rank[f as usize]));
                    sorted_factors.sort_unstable();
                    keys.extend(sorted_factors.iter().map(|&r| distinct_numbers + r));
                }
            }
            key_spans.push((begin, keys.len()));
        }
        let mut order: Vec<usize> = (0..monomials.len()).collect();
        order.sort_unstable_by(|&a, &b| {
            let ((a0, a1), (b0, b1)) = (key_spans[a], key_spans[b]);
            keys[a0..a1].cmp(&keys[b0..b1])
        });
        // The factors of a product in the canonical order.
        let mut by_rank: Vec<u32> = (0..factors.len() as u32).collect();
        by_rank.sort_unstable_by_key(|&f| factor_rank[f as usize]);
        let mut position = vec![0u32; factors.len()];
        for (r, &f) in by_rank.iter().enumerate() {
            position[f as usize] = r as u32;
        }
        let mut terms: Vec<Expr> = Vec::with_capacity(monomials.len());
        let mut ids_sorted: Vec<u32> = Vec::new();
        for i in order {
            let (start, end) = spans[i];
            let ids = &of[start..end];
            let coefficient = written(i);
            let term = match (coefficient, ids) {
                (true, []) => Expr::number(monomials[i].coefficient.clone()),
                (false, [f]) => factors[*f as usize].clone(),
                _ => {
                    ids_sorted.clear();
                    ids_sorted.extend_from_slice(ids);
                    ids_sorted.sort_unstable_by_key(|&f| position[f as usize]);
                    let mut args = Vec::with_capacity(ids.len() + 1);
                    if coefficient {
                        args.push(Expr::number(monomials[i].coefficient.clone()));
                    }
                    args.extend(ids_sorted.iter().map(|&f| factors[f as usize].clone()));
                    let product = Expr::normal(system::Times, args);
                    product.mark_evaluated(stamp);
                    product
                }
            };
            terms.push(term);
        }
        match terms.len() {
            0 => Expr::from(0),
            1 => terms.pop().expect("a term"),
            _ => {
                let sum = Expr::normal(system::Plus, terms);
                sum.mark_evaluated(stamp);
                sum
            }
        }
    }
}

/// The rank of each item in the order `cmp`, equal items sharing one.
fn ranks<T>(items: &[T], cmp: impl Fn(&T, &T) -> core::cmp::Ordering) -> Vec<u32> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_unstable_by(|&a, &b| cmp(&items[a], &items[b]));
    let mut out = vec![0u32; items.len()];
    let mut rank = 0u32;
    for (n, &i) in order.iter().enumerate() {
        if n > 0 && cmp(&items[order[n - 1]], &items[i]).is_ne() {
            rank += 1;
        }
        out[i] = rank;
    }
    out
}

/// A monomial as read: its coefficient and its bases' indices and
/// exponents.
type Sparse = (Number, Vec<(usize, i64)>);

/// The exponents of a product of two monomials, of the same width;
/// `None` on overflow.
fn add(a: &[i64], b: &[i64]) -> Option<Vec<i64>> {
    debug_assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(x, y)| x.checked_add(*y)).collect()
}

/// `monomials` with like ones added and those that add up to 0 left out.
/// Their exponent lists all have the same width.
fn merge(monomials: impl Iterator<Item = Monomial>) -> Option<Vec<Monomial>> {
    let mut sums: HashMap<Vec<i64>, Number, Fast> = HashMap::default();
    for m in monomials {
        match sums.entry(m.exponents) {
            Entry::Occupied(mut e) => {
                let c = e.get().checked_add(&m.coefficient).ok()?;
                *e.get_mut() = c;
            }
            Entry::Vacant(e) => {
                e.insert(m.coefficient);
            }
        }
    }
    Some(
        sums.into_iter()
            .filter(|(_, c)| !c.is_zero())
            .map(|(exponents, coefficient)| Monomial {
                coefficient,
                exponents,
            })
            .collect(),
    )
}

/// Whether an abort was asked for. The fast path then gives `None`, and
/// `Expand` stops before taking the general way.
fn stopped(ev: &Evaluator<'_>) -> bool {
    ev.check_abort().is_err()
}

/// Whether `b` is a plain base: a symbol, or a call whose head is a symbol,
/// outside ``System` `` and without up-values.
fn plain(ev: &Evaluator<'_>, b: &Expr) -> bool {
    let tag = match b.kind() {
        ExprKind::Symbol(id) => id,
        ExprKind::Normal { head, .. } => match head.as_symbol() {
            Some(id) => id,
            None => return false,
        },
        _ => return false,
    };
    tag.name().context() != "System`" && !ev.session.symbols.has_rules(tag, Place::Up)
}

/// A fast hasher for exponent lists and bases: a multiply and rotate per
/// word, as in rustc's. Not resistant to chosen collisions, which the
/// exponents of an expansion do not make.
type Fast = BuildHasherDefault<Mix>;

#[derive(Default)]
struct Mix(u64);

impl Mix {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

impl Hasher for Mix {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            self.add(u64::from_le_bytes(*w));
        }
        if !rest.is_empty() {
            let mut word = [0; 8];
            word[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(word));
        }
    }

    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}
