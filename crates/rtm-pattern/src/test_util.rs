// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Helpers for the tests of `for_each_expr`.

use std::collections::HashMap;

use rtm_core::{Expr, ExprKind, SymbolId};

/// What `visit` misses of the expressions a value holds, printed: the
/// nodes reachable from the handles it gives whose [`Expr::ref_count`] is
/// more than the handles found for them there (the handles given and the
/// parts of the nodes found), and the temporary symbols with more nodes
/// than found. None when `visit` gives every handle the value holds and
/// nothing else holds its nodes or its temporary symbols.
pub(crate) fn unaccounted(visit: impl FnOnce(&mut dyn FnMut(&Expr))) -> Vec<String> {
    let mut todo: Vec<Expr> = Vec::new();
    visit(&mut |e| todo.push(e.clone()));
    // One clone of each node found, and the handles to it.
    let mut found: HashMap<*const (), (Expr, usize)> = HashMap::new();
    while let Some(e) = todo.pop() {
        let entry = found.entry(e.as_ptr()).or_insert_with(|| (e.clone(), 0));
        entry.1 += 1;
        if entry.1 > 1 {
            continue;
        }
        match e.kind() {
            ExprKind::Normal { head, args } => {
                todo.push(head.clone());
                todo.extend(args.iter().cloned());
            }
            ExprKind::Association(a) => todo.extend(a.rules().iter().cloned()),
            _ => {}
        }
    }
    let mut missed: Vec<String> = found
        .values()
        // Less the clone kept here.
        .filter(|(e, handles)| e.ref_count() - 1 > *handles)
        .map(|(e, handles)| format!("{e:?}: {} references, {handles} found", e.ref_count() - 1))
        .collect();
    let mut nodes: HashMap<SymbolId, usize> = HashMap::new();
    for (e, _) in found.values() {
        if let Some(id) = e.as_symbol().filter(|id| id.is_temporary()) {
            *nodes.entry(id).or_default() += 1;
        }
    }
    for (id, n) in nodes {
        let count = id.node_count().expect("a live temporary symbol");
        if count > n {
            missed.push(format!(
                "{:?}: {count} nodes, {n} found",
                id.name().as_str()
            ));
        }
    }
    missed
}
