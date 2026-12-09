// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parser and printers for the RT-Math language (Wolfram-like syntax).
//!
//! The design is RFC 0002 ("Language syntax"), section "Parser
//! implementation". Status: the [`lexer`] is written; the parser and the
//! `FullForm`/`InputForm` printers follow.

#![warn(missing_docs)]

mod chars;
mod error;
pub mod lexer;
mod span;

pub use error::{ErrorKind, ParseError, Unclosed};
pub use span::Span;
