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
//! # Not yet
//!
//! Phase 2 builds the evaluator in steps (RFC 0007, "Phase 2 steps"). So
//! far the evaluator follows Mathematica's evaluation sequence (holding,
//! `Evaluate`, `Unevaluated`, `Sequence`, stamps, `$IterationLimit`,
//! `$RecursionLimit`, aborts), with only the attributes of the symbols that
//! control evaluation and two built-ins, `Evaluate` and
//! `CompoundExpression`. Still to come in step 5: the registration table of
//! built-ins with their attributes and messages, `Flat`, `Orderless` and
//! `Listable`, and `Failure` values with messages (a limit gives a bare
//! `Failure["RecursionLimit", <||>]` for now).

mod builtins;
mod eval;
mod kernel;
mod session;

pub use kernel::{AbortHandle, Evaluation, Event, Input, Kernel};
