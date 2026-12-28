// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a session knows about each symbol: its attributes and its
//! definitions. Kept per session, never in the global symbol table
//! (RFC 0001).

use std::collections::HashSet;
use std::rc::Rc;

use rtm_core::{Attributes, Expr, SymbolId, system};

use crate::builtins::{DEFAULTS, REGISTRY};
use crate::definitions::{Definitions, Place, Rule, Rules};

/// The attributes and definitions of a symbol, taken away by
/// [`Symbols::take`].
#[derive(Debug)]
pub(crate) struct Saved {
    attributes: Attributes,
    definitions: Option<Box<Definitions>>,
}

/// The per-symbol state of a session, indexed by symbol id.
#[derive(Debug, Clone)]
pub(crate) struct Symbols {
    attributes: Vec<Attributes>,
    /// `None` for a symbol without definitions.
    definitions: Vec<Option<Box<Definitions>>>,
    /// Whether any symbol has had up-values: until then, the evaluator
    /// does not look for them.
    up_values: bool,
    /// The temporary symbols the session made or defined, until they are
    /// released ([`collect`](Self::collect)).
    temporaries: HashSet<SymbolId>,
    /// Whether temporary symbols were made since the last collection.
    made: bool,
}

impl Symbols {
    /// The symbols of a new session: the reserved names with their
    /// registered attributes (RFC 0007, "Built-in names"), and as
    /// definitions only the built-in defaults (`Default[Plus]` is 0).
    pub(crate) fn new() -> Symbols {
        let mut symbols = Symbols {
            attributes: REGISTRY.attributes().to_vec(),
            definitions: Vec::new(),
            up_values: false,
            temporaries: HashSet::new(),
            made: false,
        };
        for &(f, position, value) in DEFAULTS {
            let mut lhs = vec![Expr::symbol(f)];
            lhs.extend(position.map(Expr::from));
            let lhs = Expr::normal(system::Default, lhs);
            // Literal and shallow: no stack check needed.
            let rule = Rule::new(&lhs, &Expr::from(value), &|| true).expect("a literal left side");
            let rules = symbols.rules_mut(f, Place::Default);
            rules.insert(rule, &|| true).expect("a literal left side");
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

    /// Whether `id` has rules at `place`.
    pub(crate) fn has_rules(&self, id: SymbolId, place: Place) -> bool {
        self.definitions
            .get(id.index())
            .and_then(|d| d.as_deref())
            .is_some_and(|d| !d.rules(place).is_empty())
    }

    /// Whether any symbol may have up-values.
    pub(crate) fn has_up_values(&self) -> bool {
        self.up_values
    }

    /// The rules of `id` at `place`, to change: copied first if the
    /// evaluator is trying them.
    pub(crate) fn rules_mut(&mut self, id: SymbolId, place: Place) -> &mut Rules {
        self.up_values |= place == Place::Up;
        self.definitions_mut(id).rules_mut(place)
    }

    /// Replaces the rules of `id` at `place` with `rules`.
    pub(crate) fn set_rules(&mut self, id: SymbolId, place: Place, rules: Rules) {
        self.up_values |= place == Place::Up && !rules.is_empty();
        self.definitions_mut(id).set_rules(place, rules);
    }

    /// The rules of `id` at `place`, if it has any there.
    pub(crate) fn rules(&self, id: SymbolId, place: Place) -> Option<Rc<Rules>> {
        let definitions = self.definitions.get(id.index())?.as_deref()?;
        let rules = definitions.rules(place);
        (!rules.is_empty()).then(|| Rc::clone(rules))
    }

    /// The definitions of `id`, to change.
    fn definitions_mut(&mut self, id: SymbolId) -> &mut Definitions {
        let i = id.index();
        if i >= self.definitions.len() {
            self.definitions.resize_with(i + 1, || None);
        }
        if self.definitions[i].is_none() && id.is_temporary() {
            self.temporaries.insert(id);
        }
        self.definitions[i].get_or_insert_default()
    }

    /// Takes the attributes and definitions of `id` away, leaving it
    /// without any, for [`put_back`](Self::put_back) (`Block`).
    pub(crate) fn take(&mut self, id: SymbolId) -> Saved {
        let i = id.index();
        Saved {
            attributes: self.attributes.get_mut(i).map_or(Attributes::EMPTY, |a| {
                std::mem::replace(a, Attributes::EMPTY)
            }),
            definitions: self.definitions.get_mut(i).and_then(Option::take),
        }
    }

    /// Gives `id` back what [`take`](Self::take) took, dropping what it
    /// got meanwhile.
    pub(crate) fn put_back(&mut self, id: SymbolId, saved: Saved) {
        self.set_attributes(id, saved.attributes);
        // Without a slot, it had no definitions to give back.
        if let Some(d) = self.definitions.get_mut(id.index()) {
            *d = saved.definitions;
        }
    }

    /// Removes the definitions of `id` at `places`; whether it had any.
    pub(crate) fn clear(&mut self, id: SymbolId, places: &[Place]) -> bool {
        let Some(Some(definitions)) = self.definitions.get_mut(id.index()) else {
            return false;
        };
        let mut cleared = false;
        for &place in places {
            if !definitions.rules(place).is_empty() {
                definitions.set_rules(place, Rules::default());
                cleared = true;
            }
        }
        cleared
    }
}

mod collect;
