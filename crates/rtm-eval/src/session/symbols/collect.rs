// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Collecting temporary symbols (RFC 0007, "Scoping and contexts").
//!
//! After each statement, a temporary symbol of the session that nothing
//! refers to but the definitions of temporary symbols nothing else refers
//! to loses its definitions, and once no node of it is left its id is
//! released (RFC 0001). What refers to a temporary symbol from outside is
//! found by trial deletion: every expression handle the temporaries'
//! definitions hold is counted, node by node, and a node with more
//! references ([`Expr::ref_count`]) than handles found is held from
//! elsewhere, as is a temporary symbol with more nodes than found. The
//! temporary symbols under those are kept, and those their definitions
//! mention, and so on; the others go, cycles too.

use std::collections::{HashMap, HashSet};

use rtm_core::{Attributes, Expr, ExprKind, SymbolId};

use super::Symbols;

impl Symbols {
    /// Records `id`, a temporary symbol, for collection.
    pub(crate) fn add_temporary(&mut self, id: SymbolId) {
        self.temporaries.insert(id);
        self.made = true;
    }

    /// Whether temporary symbols were made since the last collection.
    pub(crate) fn made_temporaries(&self) -> bool {
        self.made
    }

    /// Clears the definitions of the temporary symbols nothing outside
    /// refers to and releases those without nodes left; whether a
    /// definition went.
    pub(crate) fn collect(&mut self) -> bool {
        self.made = false;
        if self.temporaries.is_empty() {
            return false;
        }
        let defined: HashSet<SymbolId> = self
            .temporaries
            .iter()
            .copied()
            .filter(|&t| self.own_definitions(t).is_some())
            .collect();
        let kept = self.kept(&defined);
        let mut cleared = false;
        for &t in &defined {
            if !kept.contains(&t) {
                self.definitions[t.index()] = None;
                cleared = true;
            }
        }
        let temporaries: Vec<SymbolId> = self.temporaries.iter().copied().collect();
        for t in temporaries {
            if self.own_definitions(t).is_some() {
                continue;
            }
            // `None`: released, by another session.
            if t.node_count().is_none_or(|n| n == 0) && t.release().is_ok() {
                self.temporaries.remove(&t);
                if let Some(a) = self.attributes.get_mut(t.index()) {
                    *a = Attributes::EMPTY;
                }
            }
        }
        cleared
    }

    /// The definitions of `id`, if it has any.
    fn own_definitions(&self, id: SymbolId) -> Option<&crate::definitions::Definitions> {
        self.definitions.get(id.index())?.as_deref()
    }

    /// Calls `f` with each expression handle the definitions of `id` hold.
    fn for_each_expr(&self, id: SymbolId, f: &mut dyn FnMut(&Expr)) {
        if let Some(d) = self.own_definitions(id) {
            d.for_each_expr(f);
        }
    }

    /// The symbols of `defined`, temporary symbols with definitions, that
    /// something outside their definitions refers to, directly or through
    /// the definitions of others.
    fn kept(&self, defined: &HashSet<SymbolId>) -> HashSet<SymbolId> {
        let mut handles = Vec::new();
        let mut roots = Vec::new();
        for &t in defined {
            if self.own_definitions(t).is_some_and(|d| d.shared()) {
                roots.push(t);
            }
            self.for_each_expr(t, &mut |e| handles.push(e.clone()));
        }
        let found = found(handles);
        // Held from elsewhere: nodes with more references than handles
        // found (less the clone in `found`), and the temporary symbols
        // under them; temporary symbols with more nodes than found.
        let mut outside = Vec::new();
        let mut nodes: HashMap<SymbolId, usize> = HashMap::new();
        for (e, handles) in found.values() {
            if e.ref_count() - 1 > *handles {
                outside.push(e.clone());
            }
            if let Some(id) = temporary(e) {
                *nodes.entry(id).or_default() += 1;
            }
        }
        for (id, n) in nodes {
            if id.node_count().is_some_and(|count| count > n) {
                roots.push(id);
            }
        }
        // From those, through the definitions: one walk, each node once.
        let mut kept = HashSet::new();
        let mut seen = HashSet::new();
        let mut stack = outside;
        loop {
            while let Some(e) = stack.pop() {
                if seen.insert(e.as_ptr()) {
                    roots.extend(temporary(&e));
                    push_parts(&e, &mut stack);
                }
            }
            let Some(t) = roots.pop() else {
                return kept;
            };
            if defined.contains(&t) && kept.insert(t) {
                self.for_each_expr(t, &mut |e| stack.push(e.clone()));
            }
        }
    }
}

/// The nodes under `handles`, each once, with a clone of it and how many
/// handles point at it: those in `handles` and the parts of the nodes
/// found.
fn found(mut handles: Vec<Expr>) -> HashMap<*const (), (Expr, usize)> {
    let mut found: HashMap<*const (), (Expr, usize)> = HashMap::new();
    while let Some(e) = handles.pop() {
        let entry = found.entry(e.as_ptr()).or_insert_with(|| (e.clone(), 0));
        entry.1 += 1;
        if entry.1 == 1 {
            push_parts(&e, &mut handles);
        }
    }
    found
}

/// Pushes the parts of `e` onto `stack`.
fn push_parts(e: &Expr, stack: &mut Vec<Expr>) {
    match e.kind() {
        ExprKind::Normal { head, args } => {
            stack.push(head.clone());
            stack.extend(args.iter().cloned());
        }
        ExprKind::Association(a) => stack.extend(a.rules().iter().cloned()),
        ExprKind::Symbol(_) | ExprKind::Number(_) | ExprKind::String(_) => {}
    }
}

/// The symbol `e` is, if it is a temporary one.
fn temporary(e: &Expr) -> Option<SymbolId> {
    e.as_symbol().filter(|id| id.is_temporary())
}
