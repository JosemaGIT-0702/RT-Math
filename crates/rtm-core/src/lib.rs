// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expression representation, symbols, attributes and canonical ordering
//! (RFC 0001).
//!
//! Status: in progress (Phase 1). Done so far: the global symbol table
//! ([`SymbolId`]), the ``System` `` symbols with fixed ids ([`system`]) and
//! the expression type ([`Expr`]).

#![warn(missing_docs)]

mod expr;
mod hash;
mod symbol;
pub mod system;

pub use expr::{Expr, ExprKind};
pub use symbol::{SymbolError, SymbolId, SymbolName};
