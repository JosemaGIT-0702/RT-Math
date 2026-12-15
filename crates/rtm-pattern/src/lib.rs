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
//! [`Pattern::for_each_match`] then gives every match, in Mathematica's
//! order, with the [`Bindings`] of its names. A [`Host`] evaluates
//! conditions, pattern tests and `Default` values, and can stop matching;
//! [`NoEvaluation`] serves when there is no evaluator.
//!
//! ```
//! use core::ops::ControlFlow;
//! use rtm_core::{SymbolId, system};
//! use rtm_lang::{Contexts, parse};
//! use rtm_pattern::{NoEvaluation, Pattern};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let ctx = Contexts::default();
//! let p = Pattern::new(&parse("f[x__, y__]", &ctx)?)?;
//! let e = parse("f[a, b, c]", &ctx)?;
//! assert_eq!(p.matches(&e, &mut NoEvaluation), Ok(true));
//!
//! // Every match, as ReplaceList gives them: x is a, then a, b.
//! let x = SymbolId::intern("Global`x")?;
//! let mut lengths = Vec::new();
//! let _ = p.for_each_match(&e, &mut NoEvaluation, |b| {
//!     lengths.push(b.get(x).map_or(0, <[_]>::len));
//!     ControlFlow::<()>::Continue(())
//! });
//! assert_eq!(lengths, [1, 2]);
//!
//! // A name must be a symbol (Pattern::patvar).
//! let err = Pattern::new(&parse("Pattern[f[x], _]", &ctx)?).unwrap_err();
//! assert_eq!(err.tag(), (system::Pattern, "patvar"));
//! # Ok(())
//! # }
//! ```
//!
//! # Not yet
//!
//! - `Repeated`, `RepeatedNull`, `Longest` and `Shortest`: Phase 2 step
//!   4d. Until then they match nothing.
//! - `Flat`, `Orderless` and `OneIdentity` heads: Phase 2 step 7.
//! - `OrderlessPatternSequence` and `KeyValuePattern`: later; analysis
//!   reports them as unavailable.

mod error;
mod matcher;
mod pattern;

pub use error::{PatternError, PatternErrorKind};
pub use matcher::{Bindings, Host, NoEvaluation};
pub use pattern::Pattern;
