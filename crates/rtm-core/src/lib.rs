// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expression representation, symbols, attributes and canonical ordering
//! (RFC 0001).
//!
//! Status: in progress (Phase 1). Done so far: the global symbol table
//! ([`SymbolId`]), the ``System` `` symbols with fixed ids ([`system`]), the
//! expression type ([`Expr`]), the canonical order (`Ord for Expr`),
//! attributes ([`Attributes`]) and evaluation stamps ([`EvalStamp`]).

#![warn(missing_docs)]

mod attributes;
mod expr;
mod hash;
mod symbol;
pub mod system;
#[cfg(test)]
mod test_util;

pub use attributes::{Attribute, Attributes};
pub use expr::{EvalStamp, Expr, ExprKind};
pub use symbol::{SymbolError, SymbolId, SymbolName};
