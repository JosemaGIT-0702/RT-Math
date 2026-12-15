// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a session knows about each symbol: its attributes now, its
//! definitions from Phase 2 step 6. Kept per session, never in the global
//! symbol table (RFC 0001).

use rtm_core::{Attribute, Attributes, SymbolId, system};

/// The per-symbol state of a session, indexed by symbol id.
#[derive(Debug, Clone)]
pub(crate) struct Symbols {
    attributes: Vec<Attributes>,
}

/// The attributes of the symbols that control evaluation, as in
/// Mathematica, until built-ins register their own (Phase 2 step 5c).
const CONTROL: &[(SymbolId, &[Attribute])] = {
    use Attribute::{HoldAll, HoldAllComplete, HoldFirst, HoldRest, SequenceHold};
    &[
        (system::Hold, &[HoldAll]),
        (system::HoldForm, &[HoldAll]),
        (system::HoldComplete, &[HoldAllComplete]),
        (system::HoldPattern, &[HoldAll]),
        (system::Unevaluated, &[HoldAllComplete]),
        (system::CompoundExpression, &[HoldAll]),
        (system::Function, &[HoldAll]),
        (system::Condition, &[HoldAll]),
        (system::Pattern, &[HoldFirst]),
        (system::Rule, &[SequenceHold]),
        (system::RuleDelayed, &[HoldRest, SequenceHold]),
        (system::Set, &[HoldFirst, SequenceHold]),
        (system::SetDelayed, &[HoldAll, SequenceHold]),
    ]
};

impl Symbols {
    pub(crate) fn new() -> Symbols {
        let mut symbols = Symbols {
            attributes: Vec::new(),
        };
        for &(id, attributes) in CONTROL {
            symbols.set_attributes(id, Attributes::of(attributes));
        }
        symbols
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
