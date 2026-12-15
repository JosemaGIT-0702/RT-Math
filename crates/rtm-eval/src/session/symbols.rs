// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a session knows about each symbol: its attributes now, its
//! definitions from Phase 2 step 6. Kept per session, never in the global
//! symbol table (RFC 0001).

use rtm_core::{Attributes, SymbolId};

use crate::builtins::REGISTRY;

/// The per-symbol state of a session, indexed by symbol id.
#[derive(Debug, Clone)]
pub(crate) struct Symbols {
    attributes: Vec<Attributes>,
}

impl Symbols {
    /// The symbols of a new session: the reserved names with their
    /// registered attributes (RFC 0007, "Built-in names").
    pub(crate) fn new() -> Symbols {
        Symbols {
            attributes: REGISTRY.attributes().to_vec(),
        }
    }

    /// The attributes of `id`.
    pub(crate) fn attributes(&self, id: SymbolId) -> Attributes {
        self.attributes
            .get(id.index())
            .copied()
            .unwrap_or(Attributes::EMPTY)
    }

    /// Gives `id` the attributes `attributes`.
    pub(crate) fn set_attributes(&mut self, id: SymbolId, attributes: Attributes) {
        let i = id.index();
        if i >= self.attributes.len() {
            self.attributes.resize(i + 1, Attributes::EMPTY);
        }
        self.attributes[i] = attributes;
    }
}
