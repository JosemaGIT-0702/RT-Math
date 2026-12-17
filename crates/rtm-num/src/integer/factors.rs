// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The partial factorization that roots of numbers use, and perfect powers.

use std::ops::Range;
use std::sync::OnceLock;

use dashu_int::IBig;

use super::{Integer, Repr};

/// Trial division tries the primes below this bound, as Mathematica's
/// roots do: `Sqrt[65521^2 (2^61 - 1)]` is `65521 Sqrt[2^61 - 1]`, but
/// `Sqrt[65537^2 (2^61 - 1)]` stays.
const TRIAL_BOUND: u32 = 1 << 16;

/// The primes below [`TRIAL_BOUND`], by a sieve the first time.
pub(super) fn small_primes() -> &'static [u32] {
    static PRIMES: OnceLock<Vec<u32>> = OnceLock::new();
    PRIMES.get_or_init(|| {
        let n = TRIAL_BOUND as usize;
        let mut composite = vec![false; n];
        let mut primes = Vec::new();
        for i in 2..n {
            if !composite[i] {
                primes.push(i as u32);
                for j in (i * i..n).step_by(i) {
                    composite[j] = true;
                }
            }
        }
        primes
    })
}

/// The primes below [`TRIAL_BOUND`] in runs whose products fit in a
/// `u64`, with those products: one remainder of a big integer by the
/// product tells which primes of the run divide it.
fn prime_runs() -> &'static [(u64, Range<usize>)] {
    static RUNS: OnceLock<Vec<(u64, Range<usize>)>> = OnceLock::new();
    RUNS.get_or_init(|| {
        let primes = small_primes();
        let mut runs = Vec::new();
        let mut start = 0;
        while start < primes.len() {
            let mut product = 1u64;
            let mut end = start;
            while let Some(&p) = primes.get(end)
                && let Some(next) = product.checked_mul(u64::from(p))
            {
                product = next;
                end += 1;
            }
            runs.push((product, start..end));
            start = end;
        }
        runs
    })
}

impl Integer {
    /// `|self|` as factors `(m, k)`, `|self| = ∏ m^k`, the way exact roots
    /// take numbers apart: the primes below 2^16 by trial division, then
    /// what is left as a perfect power `m^k` with the largest `k`, whatever
    /// `m` is. `12` gives `[(2, 2), (3, 1)]`, `3 (2^61 - 1)^2` gives
    /// `[(3, 1), (2^61 - 1, 2)]`; `m` can be composite, as in
    /// `(65537 · 65539)^2`. Sorted by `m`; empty for 0 and ±1.
    pub fn partial_factors(&self) -> Vec<(Integer, u64)> {
        let mut factors = Vec::new();
        if self.is_zero() {
            return factors;
        }
        let mut rest = self.abs();
        let primes = small_primes();
        // Above 2^63: a run of primes at a time (see `prime_runs`), until
        // what is left fits in `i64`.
        let mut tried = 0;
        if let Repr::Big(big) = &rest.0 {
            let mut n: IBig = (**big).clone();
            'runs: for (product, run) in prime_runs() {
                // Dividing by one prime of the run leaves the remainders by
                // the others as they were.
                let r = &n % *product;
                for i in run.clone() {
                    let p = u64::from(primes[i]);
                    if !r.is_multiple_of(p) {
                        continue;
                    }
                    let mut k = 0;
                    while &n % p == 0 {
                        n /= p;
                        k += 1;
                    }
                    factors.push((Integer::from(p), k));
                    if i64::try_from(&n).is_ok() {
                        tried = i + 1;
                        break 'runs;
                    }
                }
                tried = run.end;
            }
            rest = Integer::from_ibig(n);
        }
        if let Repr::Small(n) = rest.0 {
            // Below 2^63: the primes up to its square root, all in u64.
            let mut n = n.unsigned_abs();
            for &p in &primes[tried..] {
                let p = u64::from(p);
                if p * p > n {
                    break;
                }
                let mut k = 0;
                while n.is_multiple_of(p) {
                    n /= p;
                    k += 1;
                }
                if k > 0 {
                    factors.push((Integer::from(p), k));
                }
            }
            rest = Integer::from(n);
        }
        if !rest.is_one() {
            // No prime factor below 2^16 is left, so a root of `rest` is
            // above 2^16 and has at least 17 bits (a prime left below 2^16
            // has no root and stays as it is).
            let (m, k) = rest.perfect_power_above(17);
            factors.push((m, k));
        }
        factors.sort();
        factors
    }

    /// `self` as `m^k` with the largest `k`: `(2, 3)` for 8, `(6, 2)` for
    /// 36, `(12, 1)` for 12, `(self, 1)` for 0 and 1. Exponents are found
    /// up to 65521, the largest prime tried, which only numbers of more
    /// than 65521 bits could exceed.
    ///
    /// # Panics
    ///
    /// If `self` is negative.
    pub fn perfect_power(&self) -> (Integer, u64) {
        assert!(!self.is_negative(), "perfect_power({self})");
        self.perfect_power_above(2)
    }

    /// [`perfect_power`](Self::perfect_power), knowing that any root of
    /// `self` other than itself has at least `bits >= 2` bits.
    fn perfect_power_above(&self, bits: u64) -> (Integer, u64) {
        let mut m = self.clone();
        let mut k = 1;
        if m.is_zero() || m.is_one() {
            return (m, k);
        }
        // A p-th power of a root with `bits` bits has at least
        // p (bits - 1) + 1 bits. After a root is taken the primes start
        // again: 64 = 8^2 = 2^6 needs 2 twice.
        'search: loop {
            for &p in small_primes() {
                let p = u64::from(p);
                if p * (bits - 1) + 1 > m.bit_len() {
                    break 'search;
                }
                if let Some(r) = m.root_exact(p as usize) {
                    m = r;
                    k *= p;
                    continue 'search;
                }
            }
            break;
        }
        (m, k)
    }
}
