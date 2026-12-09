// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parser and printers for the RT-Math language (Wolfram-like syntax).
//!
//! The design is RFC 0002 ("Language syntax"), section "Parser
//! implementation". Status: the [`lexer`], name resolution ([`Contexts`]),
//! the parser ([`Parser`], [`parse`]) for `FullForm` and most operators
//! (arithmetic, comparison, logic, patterns, rules, assignments, pure
//! functions), and the `FullForm` printer ([`full_form`]) are written; the
//! remaining operators and `InputForm` follow.
//!
//! ```
//! use rtm_lang::{Contexts, full_form, parse};
//!
//! let ctx = Contexts::default();
//! let expr = parse("f[x, {1.5, \"s\"}] - 2 y^2 < 1 && !b", &ctx).unwrap();
//! assert_eq!(
//!     full_form(&expr, &ctx).to_string(),
//!     "And[Less[Plus[f[x, List[1.5`, \"s\"]], Times[-2, Power[y, 2]]], 1], Not[b]]"
//! );
//! ```

#![warn(missing_docs)]

mod chars;
mod context;
mod error;
pub mod lexer;
mod ops;
mod parser;
mod print;
mod span;

pub use context::{Contexts, InvalidContext};
pub use error::{ErrorKind, ParseError, Unclosed};
pub use parser::{MAX_DEPTH, Parsed, Parser, parse};
pub use print::{FullForm, full_form};
pub use span::Span;
