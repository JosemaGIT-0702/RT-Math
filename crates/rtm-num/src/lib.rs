// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exact and arbitrary-precision numbers: integers, rationals, finite fields, reals.
//!
//! The number tower is specified in RFC 0001 ("Number tower"). The big-number
//! backend (`dashu`) is an implementation detail: no backend type appears in
//! this crate's public API, so the backend can change without breaking
//! dependents.
//!
//! Status: Phase 1, in progress. Done: [`Integer`], [`Rational`], [`Real`],
//! [`Number`], which holds any of them, and prime fields ([`PrimeField`],
//! whose elements are [`Zp`]), with the tools of modular algorithms:
//! [`Integer::chinese_remainder`] and [`Rational::reconstruct`].

mod error;
mod integer;
mod modular;
mod number;
mod rational;
mod real;
#[cfg(test)]
mod test_util;
mod zp;

pub use error::{ModulusError, NumError, ParseNumberError};
pub use integer::Integer;
pub use number::Number;
pub use rational::Rational;
pub use real::{Precision, Real};
pub use zp::{PrimeField, Zp};
