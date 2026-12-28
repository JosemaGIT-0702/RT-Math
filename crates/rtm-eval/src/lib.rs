// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The evaluator: sessions, the evaluation sequence, attributes and the
//! built-in functions. The design is RFC 0007.
//!
//! A [`Kernel`] runs one session on a thread of its own, with a stack large
//! enough for deep evaluations; the session is never touched from other
//! threads. Programs hand it inputs, source text or expressions, with
//! [`Kernel::evaluate`], and read the [`Event`]s of each input as they
//! happen (the [`Evaluation`] iterator): messages arrive while the
//! evaluation runs, before its result. An [`AbortHandle`] stops the running
//! evaluation, as Ctrl-C does.
//!
//! ```
//! use rtm_eval::{Event, Kernel};
//!
//! let kernel = Kernel::start()?;
//! for event in kernel.evaluate("f[x]") {
//!     match event {
//!         Event::Result(e) => assert_eq!(kernel.input_form(&e), "f[x]"),
//!         other => panic!("{other:?}"),
//!     }
//! }
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # Built-in functions
//!
//! Built-ins register in a table, each with its attributes, its messages
//! and its Rust function, or none for a symbol that stands for itself
//! (`List`, `Hold`, `Rule`, the pattern heads). Every other reserved
//! ``System` `` name is `Protected` only, and calling it gives a `Failure`
//! with `General::unavail` (RFC 0007, "Built-in names"). An error makes a
//! call's value a `Failure` in Mathematica's layout (RFC 0002, deviation
//! 15), and its message is sent as an [`Event::Message`] before the value.
//!
//! # Performance
//!
//! `cargo bench -p rtm-eval` times the evaluation sequence on fresh
//! expressions, attributes, built-in calls and failures, then definitions
//! (looked up, tried in turn, made), recursion through them, replacement
//! and the matching functions, pure functions, arithmetic and `Expand`;
//! the results, and Mathematica's on the same inputs, are in RFC 0007
//! ("Performance").
//!
//! # Not yet
//!
//! Phase 2 builds the evaluator in steps (RFC 0007, "Phase 2 steps"). So
//! far it follows Mathematica's evaluation sequence (holding, `Evaluate`,
//! `Unevaluated`, `Sequence`, `Flat`, `Listable`, `Orderless`, stamps,
//! `$IterationLimit`, `$RecursionLimit`, aborts), issues messages (printed
//! as [`Event::Message`], logged in `$MessageList` and `$MessageFailures`,
//! located in the source) and has `Evaluate`, `CompoundExpression`,
//! `Attributes`, `SetAttributes`, `ClearAttributes`, `Association` (which
//! makes `<|…|>`; functions on associations come in step 10), `Message`,
//! `MessageName`, the assignments (`Set`, `SetDelayed`, `UpSet`,
//! `UpSetDelayed`, `TagSet`, `TagSetDelayed`, `Unset`, `TagUnset`),
//! `Clear`, `ClearAll`, `Protect`, `Unprotect`, `Default`, and `OwnValues`,
//! `DownValues`, `UpValues`, `SubValues`, `DefaultValues` and `Messages`:
//! definitions apply in the order of RFC 0007 ("Definitions"), message
//! texts defined by programs are used, rules match parts of calls of
//! `Flat` heads, and the limits are assigned as variables; `ReplaceAll`,
//! `Replace` (with levels), `ReplaceRepeated` and
//! `ReplaceList`; and `MatchQ`, `Cases`, `Position`, `Count`, `FreeQ`,
//! `MemberQ` and `DeleteCases`; and arithmetic so far: `Plus`, `Times`,
//! `Minus`, `Subtract`, `Divide`, `Power`, `Sqrt` and the infinities,
//! with `$MaxResultSize` bounding exact powers, and roots of numbers and
//! their products in Mathematica's form; and `Sort`, `OrderedQ` and
//! `Order` in the user order, in which sums and products also print; and
//! `Expand`, with `$MaxResultSize` bounding the expansion before it is
//! computed, and sums of monomials multiplied without the evaluator; and
//! `Exp`, `Log`, `Sin`, `Cos` and `Tan`, with machine values, exact
//! special values and powers with inexact exponents; and `N`, `NumericQ`
//! and the constants `Pi` and `E` (machine values; at more digits only
//! exact numbers until Phase 3); and `Function`, applied with named
//! parameters or slots, `With` and `Module`, their variables put in where
//! they are free and scoping constructs inside renamed as in Mathematica,
//! `Module`'s temporary symbols numbered by `$ModuleNumber` and collected
//! after each statement when nothing refers to them; `Block`, which
//! clears its variables and session settings for the time of its body;
//! and contexts (`$Context`, `$ContextPath`, `Begin`, `End`,
//! `BeginPackage`, `EndPackage`, `Context`), each statement read with the
//! session's.
//! Operator
//! forms (`ReplaceAll[rules]`) come later, `Off`, `On`, `Quiet` and
//! `Check` with step 10.

mod attributes;
mod builtins;
mod definitions;
mod eval;
mod failure;
mod kernel;
mod levels;
mod session;
#[cfg(test)]
mod testing;

pub use failure::{Message, Severity};
pub use kernel::{AbortHandle, Evaluation, Event, Input, Kernel};
