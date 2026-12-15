// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The table is global and shared by every test in the process, so each test
// uses names under its own context.

use proptest::prelude::*;

use super::*;
use crate::system;

fn sym(name: &str) -> SymbolId {
    SymbolId::intern(name).unwrap()
}

/// A valid symbol name part: a letter or `$`, then letters, digits and `$`,
/// with some non-ASCII letters and digits.
fn name_part() -> impl Strategy<Value = String> {
    "[a-zA-Zα-ω$][a-zA-Z0-9α-ω٣$]{0,6}"
}

/// A valid full name: one to three contexts, then a short name.
fn full_name(test_context: &'static str) -> impl Strategy<Value = String> {
    (prop::collection::vec(name_part(), 0..3), name_part()).prop_map(move |(contexts, short)| {
        let mut name = format!("{test_context}`");
        for context in contexts {
            name.push_str(&context);
            name.push('`');
        }
        name + &short
    })
}

#[test]
fn system_symbols_have_their_fixed_ids() {
    for (index, name) in system::NAMES.iter().enumerate() {
        let id = SymbolId::lookup(name).unwrap();
        assert_eq!(id.index(), index);
        assert_eq!(id.name().as_str(), *name);
        assert!(!id.is_temporary());
    }
    assert_eq!(system::Plus.name().as_str(), "System`Plus");
    assert_eq!(sym("System`ReplaceAll"), system::ReplaceAll);
    assert_eq!(system::Temporary.index(), system::NAMES.len() - 1);
}

#[test]
fn interning_is_idempotent_and_ids_are_distinct() {
    let x = sym("InternTest`x");
    assert_eq!(sym("InternTest`x"), x);
    assert_ne!(sym("InternTest`y"), x);
    // The same short name in another context is another symbol.
    assert_ne!(sym("InternTest`Private`x"), x);
    assert_eq!(SymbolId::lookup("InternTest`x"), Some(x));
    assert_eq!(SymbolId::lookup("InternTest`never"), None);
}

#[test]
fn names_split_into_context_and_short_name() {
    let name = sym("SplitTest`Private`f$1").name();
    assert_eq!(name.as_str(), "SplitTest`Private`f$1");
    assert_eq!(name.context(), "SplitTest`Private`");
    assert_eq!(name.short(), "f$1");
    assert_eq!(name.to_string(), "SplitTest`Private`f$1");
    let greek = sym("$SplitTest`α2").name();
    assert_eq!((greek.context(), greek.short()), ("$SplitTest`", "α2"));
}

#[test]
fn invalid_names_are_errors() {
    use SymbolError::*;
    let cases = [
        ("x", NoContext),
        ("", NoContext),
        ("Global`", EmptyPart),
        ("`x", EmptyPart),
        ("A``x", EmptyPart),
        ("Global`1x", StartsWithDigit),
        ("1A`x", StartsWithDigit),
        ("Global`٣x", StartsWithDigit),
        ("Global`x_", InvalidCharacter),
        ("Global`x y", InvalidCharacter),
        ("Global`x-y", InvalidCharacter),
        ("Glo bal`x", InvalidCharacter),
    ];
    for (name, error) in cases {
        assert_eq!(SymbolId::intern(name), Err(error), "{name:?}");
        assert_eq!(SymbolId::intern_temporary(name), Err(error), "{name:?}");
        assert_eq!(SymbolId::lookup(name), None, "{name:?}");
    }
}

#[test]
fn temporary_symbols_carry_their_flag() {
    let t = SymbolId::intern_temporary("TempTest`x$1").unwrap();
    assert!(t.is_temporary());
    assert!(!sym("TempTest`x").is_temporary());
    // Typing the name later finds the same temporary symbol.
    assert_eq!(sym("TempTest`x$1"), t);
    // A temporary symbol is always new.
    assert_eq!(
        SymbolId::intern_temporary("TempTest`x$1"),
        Err(SymbolError::NameTaken)
    );
    assert_eq!(
        SymbolId::intern_temporary("TempTest`x"),
        Err(SymbolError::NameTaken)
    );
    assert_eq!(
        SymbolId::intern_temporary("System`Plus"),
        Err(SymbolError::NameTaken)
    );
}

#[test]
fn names_order_short_name_first_then_context() {
    let order = [
        "OrderTest`Pi",
        "OrderTest`B`Pi",
        "OrderTest`a",
        "OrderTest`ab",
        "OrderTest`A`ab",
        "OrderTest`b",
        "OrderTest`x$2",
        "OrderTest`α",
    ];
    for (i, a) in order.iter().enumerate() {
        for (j, b) in order.iter().enumerate() {
            assert_eq!(sym(a).cmp_by_name(sym(b)), i.cmp(&j), "{a} vs {b}");
        }
    }
}

#[test]
fn chunks_cover_every_id_without_gaps() {
    assert_eq!(locate(0), (0, 0));
    assert_eq!(locate(63), (0, 63));
    assert_eq!(locate(64), (1, 0));
    assert_eq!(locate(191), (1, 127));
    assert_eq!(locate(192), (2, 0));
    let (last_chunk, _) = locate(MAX_SYMBOLS as u32 - 1);
    assert!(last_chunk < CHUNKS);
    // Each chunk starts right after the previous one ends.
    for chunk in 1..CHUNKS - 1 {
        let start = (1u64 << (FIRST_BITS as usize + chunk)) - (1 << FIRST_BITS);
        assert_eq!(locate(start as u32), (chunk, 0));
        assert_eq!(
            locate(start as u32 - 1),
            (chunk - 1, (1 << (FIRST_BITS as usize + chunk - 1)) - 1)
        );
    }
}

#[test]
fn concurrent_interning_agrees_on_ids() {
    let names: Vec<String> = (0..2000).map(|i| format!("ThreadTest`s{i}")).collect();
    let results: Vec<Vec<SymbolId>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|t| {
                let names = &names;
                scope.spawn(move || {
                    // Each thread walks the names from a different start.
                    let n = names.len();
                    let mut ids = vec![None; n];
                    for k in 0..n {
                        let i = (k + t * 251) % n;
                        ids[i] = Some(sym(&names[i]));
                    }
                    ids.into_iter().map(Option::unwrap).collect()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for ids in &results[1..] {
        assert_eq!(ids, &results[0]);
    }
    for (name, id) in names.iter().zip(&results[0]) {
        assert_eq!(id.name().as_str(), name);
    }
}

#[test]
fn symbol_types_are_thread_safe() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SymbolId>();
    assert_send_sync::<SymbolName>();
}

proptest! {
    #[test]
    fn valid_names_round_trip(name in full_name("PropTest")) {
        let id = sym(&name);
        let full = id.name();
        prop_assert_eq!(full.as_str(), name.as_str());
        prop_assert_eq!(SymbolId::lookup(&name), Some(id));
        prop_assert_eq!(format!("{}{}", full.context(), full.short()), name);
        prop_assert!(!full.short().contains('`'));
    }

    #[test]
    fn name_order_is_short_name_then_context(a in full_name("PropOrder"), b in full_name("PropOrder")) {
        let (x, y) = (sym(&a), sym(&b));
        let key = |id: SymbolId| {
            let n = id.name();
            (n.short().to_owned(), n.context().to_owned())
        };
        prop_assert_eq!(x.cmp_by_name(y), key(x).cmp(&key(y)));
        prop_assert_eq!(x.cmp_by_name(y) == Ordering::Equal, x == y);
    }
}

#[test]
fn all_lists_every_live_symbol_by_id() {
    let before: Vec<_> = SymbolId::all().collect();
    assert_eq!(before[..system::NAMES.len()], {
        let fixed: Vec<_> = (0..system::NAMES.len())
            .map(|i| sym(system::NAMES[i]))
            .collect();
        fixed
    });
    let fresh = sym("AllTest`fresh");
    let after: Vec<_> = SymbolId::all().collect();
    assert!(after.contains(&fresh));
    // By increasing id; only released ids (other tests release some) are
    // missing.
    assert!(after.is_sorted_by_key(|id| id.index()));
    for (id, next) in after.iter().zip(&after[1..]) {
        for gap in id.index() + 1..next.index() {
            let missing = SymbolId::from_index(gap as u32);
            // Released, or reused since by a test running alongside.
            assert!(missing.is_temporary());
        }
    }
}

#[test]
fn reserved_names_exist_from_the_start() {
    let names: Vec<&str> = system::reserved().collect();
    // Mathematica 15.0.1 has 7773 plain System` names; C and K are freed.
    assert!(names.len() > 7000, "{}", names.len());
    assert!(names.is_sorted_by(|a, b| a < b), "sorted and unique");
    for short in &names {
        let full = format!("System`{short}");
        assert!(validate(&full).is_ok(), "{short}");
        assert!(SymbolId::lookup(&full).is_some(), "{short}");
    }
    for freed in ["C", "K"] {
        assert!(!names.contains(&freed));
        assert_eq!(SymbolId::lookup(&format!("System`{freed}")), None);
    }
    // Every constant is a reserved name.
    for full in system::NAMES {
        let short = full.strip_prefix("System`").unwrap();
        assert!(names.binary_search(&short).is_ok(), "{short}");
    }
    // Not implemented yet, but reserved.
    assert!(SymbolId::lookup("System`Integrate").is_some());
    // They are the first ids.
    let ids: Vec<SymbolId> = system::reserved_ids().collect();
    assert_eq!(ids.len(), names.len());
    assert!(ids.iter().all(|&id| system::is_reserved(id)));
    assert!(ids.iter().all(|id| id.name().context() == "System`"));
    assert!(!system::is_reserved(
        SymbolId::intern("Global`notReserved").unwrap()
    ));
}

// --- Counting and releasing temporary symbols ---
// Reusing released ids is tested in `tests/temporary.rs`, a process of its
// own, since tests here run in parallel and could take each other's ids.

use crate::Expr;

fn temp(name: &str) -> SymbolId {
    SymbolId::intern_temporary(name).unwrap()
}

#[test]
fn temporary_symbols_count_their_nodes() {
    let t = temp("CountTest`x$1");
    assert_eq!(t.node_count(), Some(0));
    assert_eq!(sym("CountTest`y").node_count(), None);

    let a = Expr::symbol(t);
    let b = Expr::symbol(t);
    assert_eq!(t.node_count(), Some(2));
    // A clone shares its node.
    let c = a.clone();
    assert_eq!(t.node_count(), Some(2));
    // Nodes inside normal expressions and associations count too.
    let f = Expr::normal(Expr::symbol(t), [Expr::symbol(t), a.clone()]);
    let rule = Expr::normal(system::Rule, [Expr::symbol(t), Expr::from(1)]);
    let assoc = Expr::association([rule]).unwrap();
    assert_eq!(t.node_count(), Some(5));
    drop((a, b, c));
    // `f` still holds the node `a` was.
    assert_eq!(t.node_count(), Some(4));
    drop((f, assoc));
    assert_eq!(t.node_count(), Some(0));
}

#[test]
fn deep_expressions_uncount_their_nodes() {
    let t = temp("CountTest`deep$1");
    let mut e = Expr::symbol(t);
    for _ in 0..100_000 {
        e = Expr::normal(Expr::symbol(t), [e]);
    }
    assert_eq!(t.node_count(), Some(100_001));
    drop(e);
    assert_eq!(t.node_count(), Some(0));
}

#[test]
fn only_unused_temporary_symbols_are_released() {
    assert_eq!(
        sym("ReleaseTest`x").release(),
        Err(ReleaseError::NotTemporary)
    );
    let t = temp("ReleaseTest`x$1");
    let node = Expr::symbol(t);
    assert_eq!(t.release(), Err(ReleaseError::InUse(1)));
    drop(node);
    let generation = t.generation();
    assert_eq!(t.release(), Ok(()));
    assert_eq!(t.release(), Err(ReleaseError::Released));
    assert_eq!(t.generation(), generation + 1);
    assert_eq!(t.node_count(), None);
    // The name is forgotten: interning it again makes an ordinary symbol.
    assert_eq!(SymbolId::lookup("ReleaseTest`x$1"), None);
    assert!(!SymbolId::all().any(|id| id == t));
    let again = sym("ReleaseTest`x$1");
    assert_ne!(again, t);
    assert!(!again.is_temporary());
    assert_eq!(
        ReleaseError::InUse(2).to_string(),
        "the symbol is still in 2 expression nodes"
    );
}

#[test]
#[should_panic(expected = "used after it was released")]
fn a_released_id_builds_no_expression() {
    let t = temp("ReleaseTest`gone$1");
    t.release().unwrap();
    Expr::symbol(t);
}

#[test]
fn counts_hold_under_threads() {
    let t = temp("CountTest`threads$1");
    let keep = Expr::symbol(t);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                for _ in 0..10_000 {
                    let e = Expr::normal(Expr::symbol(t), [keep.clone(), Expr::symbol(t)]);
                    drop(e);
                }
            });
        }
    });
    assert_eq!(t.node_count(), Some(1));
}
