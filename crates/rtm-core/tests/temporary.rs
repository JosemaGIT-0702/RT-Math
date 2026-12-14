// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reusing the ids of released temporary symbols (RFC 0001, "Symbols"). One
//! test in a process of its own, so no other test takes the released ids.

use rtm_core::{Expr, SymbolId};

#[test]
fn released_ids_go_to_new_temporary_symbols() {
    let temp = |name: &str| SymbolId::intern_temporary(name).unwrap();
    let a = temp("Reuse`a$1");
    let b = temp("Reuse`b$1");
    let ids_before = SymbolId::all().count();
    let generation = a.generation();
    a.release().unwrap();
    b.release().unwrap();
    assert_eq!(SymbolId::all().count(), ids_before - 2);

    // The last released id comes first; an ordinary symbol takes no
    // released id.
    let ordinary = SymbolId::intern("Reuse`plain").unwrap();
    assert!(ordinary != a && ordinary != b);
    let c = temp("Reuse`c$1");
    let d = temp("Reuse`d$1");
    assert_eq!((c, d), (b, a));
    assert_eq!(d.generation(), generation + 1);

    // The reused id is the new symbol in every respect.
    assert_eq!(d.name().as_str(), "Reuse`d$1");
    assert!(d.is_temporary());
    assert_eq!(d.node_count(), Some(0));
    assert_eq!(SymbolId::lookup("Reuse`d$1"), Some(d));
    assert_eq!(SymbolId::lookup("Reuse`a$1"), None);
    let node = Expr::symbol(d);
    assert_eq!(d.node_count(), Some(1));
    assert_eq!(format!("{node:?}"), "d$1");
    // Its order and hash are the new name's, as for a symbol never reused.
    let fresh = Expr::symbol(temp("Reuse`d$2"));
    assert_eq!(
        node.cmp(&fresh),
        "d$1".cmp("d$2"),
        "ordered by the new name"
    );
    let x = Expr::symbol(SymbolId::intern("Reuse`x").unwrap());
    assert!(node > Expr::symbol(c) && node < x);
    // New ids are handed out once no released one is left.
    let e = temp("Reuse`e$1");
    assert!(e.index() > d.index().max(c.index()));
    drop((node, fresh));
    assert_eq!(d.node_count(), Some(0));
}
