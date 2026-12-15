// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a session knows about each symbol: its attributes and its
//! definitions. Kept per session, never in the global symbol table
//! (RFC 0001).

use std::rc::Rc;

use rtm_core::{Attributes, SymbolId};

use crate::builtins::REGISTRY;
use crate::definitions::{Definitions, Place, Rules};

/// The per-symbol state of a session, indexed by symbol id.
#[derive(Debug, Clone)]
pub(crate) struct Symbols {
    attributes: Vec<Attributes>,
    /// `None` for a symbol without definitions.
    definitions: Vec<Option<Box<Definitions>>>,
}

impl Symbols {
    /// The symbols of a new session: the reserved names with their
    /// registered attributes (RFC 0007, "Built-in names"), and no
    /// definitions.
    pub(crate) fn new() -> Symbols {
        Symbols {
            attributes: REGISTRY.attributes().to_vec(),
            definitions: Vec::new(),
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

    /// The rules of `id` at `place`, if it has any there.
    pub(crate) fn rules(&self, id: SymbolId, place: Place) -> Option<Rc<Rules>> {
        let definitions = self.definitions.get(id.index())?.as_deref()?;
        let rules = definitions.rules(place);
        (!rules.is_empty()).then(|| Rc::clone(rules))
    }

    /// The definitions of `id`, to change.
    pub(crate) fn definitions_mut(&mut self, id: SymbolId) -> &mut Definitions {
        let i = id.index();
        if i >= self.definitions.len() {
            self.definitions.resize_with(i + 1, || None);
        }
        self.definitions[i].get_or_insert_default()
    }

    /// Removes the definitions of `id`; whether it had any.
    pub(crate) fn clear(&mut self, id: SymbolId) -> bool {
        self.definitions
            .get_mut(id.index())
            .and_then(Option::take)
            .is_some_and(|d| !d.is_empty())
    }
}
