// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Pattern matching.
//!
//! This crate matches patterns such as `f[x_, y__Integer]` against
//! expressions, with Mathematica's semantics. It knows nothing about
//! sessions: where matching must evaluate something (`Condition`,
//! `PatternTest`, `Optional` defaults), it will call back into the
//! evaluator through a trait. The design is RFC 0007 ("Pattern matching").
//!
//! A pattern is analyzed once into a [`Pattern`], which checks it and
//! prepares it for matching; a malformed one is a [`PatternError`].
//!
//! ```
//! use rtm_core::{Expr, SymbolId, system};
//! use rtm_pattern::{Pattern, PatternErrorKind};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let x = Expr::symbol(SymbolId::intern("Global`x")?);
//! let blank = Expr::normal(system::Blank, []);
//! let x_ = Expr::normal(system::Pattern, [x.clone(), blank]);
//! let f = Expr::symbol(SymbolId::intern("Global`f")?);
//!
//! // f[x_, x_]: one name, one slot.
//! let p = Pattern::new(&Expr::normal(f, [x_.clone(), x_]))?;
//! assert_eq!(p.names(), [SymbolId::intern("Global`x")?]);
//!
//! // Pattern[f[x], _]: a name must be a symbol (Pattern::patvar).
//! let bad = Expr::normal(system::Pattern, [Expr::normal(x, []), Expr::normal(system::Blank, [])]);
//! let err = Pattern::new(&bad).unwrap_err();
//! assert_eq!(err.kind(), PatternErrorKind::PatternName);
//! assert_eq!(err.tag(), (system::Pattern, "patvar"));
//! # Ok(())
//! # }
//! ```
//!
//! # Not yet
//!
//! - Matching itself, `Condition`, `PatternTest`, defaults and repeats:
//!   the rest of Phase 2 step 4.
//! - `Flat`, `Orderless` and `OneIdentity` heads: Phase 2 step 7.
//! - `OrderlessPatternSequence` and `KeyValuePattern`: later; analysis
//!   reports them as unavailable.

mod error;
mod pattern;

pub use error::{PatternError, PatternErrorKind};
pub use pattern::Pattern;
