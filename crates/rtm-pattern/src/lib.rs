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
//! conditions, pattern tests and `Default` values, gives the attributes of
//! heads (the arguments of an `Orderless` head match in any order, those
//! of a `Flat` head take runs of arguments, and a `OneIdentity` head with
//! `Optional` arguments matches as its one present argument), and can stop
//! matching; [`NoEvaluation`] serves when there is no evaluator.
//! [`Pattern::for_each_part_match`] matches part of a call of a `Flat`
//! head, as rules do in `ReplaceAll` and definitions, and [`Part`] puts a
//! value in its place. A [`Template`] puts
//! the values of a match into an expression, such as a rule's right side,
//! and [`substitute`] does it once; [`substitute_scoped`] puts the values
//! of the variables of a `Function` or a `With` into its body, which
//! scoping constructs that have them as local variables keep out of.
//!
//! ```
//! use core::ops::ControlFlow;
//! use rtm_core::{SymbolId, system};
//! use rtm_lang::{Contexts, parse};
//! use rtm_pattern::{NoEvaluation, Pattern, Template};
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
//! // The right side of f[x__, y__] :> g[y, x], for the first match.
//! let rhs = Template::new(&parse("g[y, x]", &ctx)?, p.names());
//! let first = p.for_each_match(&e, &mut NoEvaluation, |b| {
//!     ControlFlow::Break(rhs.instantiate(b))
//! });
//! assert_eq!(first, Ok(ControlFlow::Break(parse("g[b, c, a]", &ctx)?)));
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
//! - `OrderlessPatternSequence`, `KeyValuePattern`, and priorities in
//!   `Longest[p, n]` and `Shortest[p, n]`: later; analysis reports them as
//!   unavailable.

mod error;
mod matcher;
mod pattern;
mod template;

pub use error::{PatternError, PatternErrorKind};
pub use matcher::{Bindings, Host, NoEvaluation, Part};
pub use pattern::Pattern;
pub use template::{Template, substitute, substitute_scoped};

#[cfg(test)]
mod test_util;
