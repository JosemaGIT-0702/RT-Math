// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expression representation, symbols, attributes and canonical ordering
//! (RFC 0001).
//!
//! Status: in progress (Phase 1). Done so far: the global symbol table
//! ([`SymbolId`]) and the ``System` `` symbols with fixed ids ([`system`]).

#![warn(missing_docs)]

mod symbol;
pub mod system;

pub use symbol::{SymbolError, SymbolId, SymbolName};
