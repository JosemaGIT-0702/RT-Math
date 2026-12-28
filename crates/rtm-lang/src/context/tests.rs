// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Name resolution tests. The symbol table is global and shared by tests
//! running in parallel, so each test uses contexts of its own. The cases
//! marked "Mathematica" were checked with Mathematica 2026-12-09.

use rtm_core::system;

use super::*;

fn id(name: &str) -> SymbolId {
    SymbolId::intern(name).unwrap()
}

fn ctx(context: &str, path: &[&str]) -> Contexts {
    Contexts::new(context, path).unwrap()
}

#[test]
fn default_contexts() {
    let ctx = Contexts::default();
    assert_eq!(ctx.context(), "Global`");
    assert_eq!(ctx.path().collect::<Vec<_>>(), ["System`", "Global`"]);
    assert_eq!(ctx.resolve("List"), Ok(system::List));
    assert_eq!(ctx.resolve("TDefault`x"), Ok(id("TDefault`x")));
}

#[test]
fn reserved_names_are_system_symbols() {
    // Every plain System` name reads as System`, implemented or not; the
    // freed C and K (deviation 7) read as Global`.
    let ctx = Contexts::default();
    for name in ["Integrate", "Sin", "Now", "$Version", "MainSolve"] {
        let resolved = ctx.resolve(name).unwrap();
        assert_eq!(resolved.name().context(), "System`", "{name}");
    }
    assert_eq!(ctx.resolve("C"), Ok(id("Global`C")));
    assert_eq!(ctx.resolve("K"), Ok(id("Global`K")));
}

#[test]
fn context_names() {
    for good in ["Global`", "a`b`", "$x1`", "α`"] {
        assert!(Contexts::new(good, [good]).is_ok(), "{good}");
    }
    for bad in ["Global", "", "`", "1a`", "a``", "a`b", "`a`", "a b`"] {
        assert_eq!(
            Contexts::new(bad, ["System`"]),
            Err(InvalidContext(bad.into())),
            "{bad}"
        );
        assert!(Contexts::new("Global`", [bad]).is_err(), "{bad}");
    }
}

#[test]
fn path_comes_before_context() {
    // Mathematica: $Context Ctx2`, $ContextPath {System`}; Ctx2`Sin exists,
    // yet Sin is System`Sin.
    let shadowed = id("TRes1`Plus");
    assert_eq!(
        ctx("TRes1`", &["System`"]).resolve("Plus"),
        Ok(system::Plus)
    );
    // Mathematica: with Ctx2` first on the path, Sin is Ctx2`Sin.
    assert_eq!(
        ctx("TRes1`", &["TRes1`", "System`"]).resolve("Plus"),
        Ok(shadowed)
    );
}

#[test]
fn path_order() {
    let in_a = id("TRes2A`foo");
    let in_b = id("TRes2B`foo");
    // Mathematica: the first context on the path wins.
    assert_eq!(
        ctx("TRes2C`", &["TRes2A`", "TRes2B`", "System`"]).resolve("foo"),
        Ok(in_a)
    );
    assert_eq!(
        ctx("TRes2C`", &["TRes2B`", "TRes2A`"]).resolve("foo"),
        Ok(in_b)
    );
    // Mathematica: even over an existing symbol in $Context.
    assert_eq!(
        ctx("TRes2B`", &["TRes2A`", "System`"]).resolve("foo"),
        Ok(in_a)
    );
}

#[test]
fn new_and_relative_names() {
    let ctx = ctx("TRes3`", &["System`"]);
    assert_eq!(SymbolId::lookup("TRes3`fresh"), None);
    // Mathematica: a new short name goes to $Context, `a`b is relative.
    assert_eq!(ctx.resolve("fresh"), Ok(id("TRes3`fresh")));
    assert_eq!(ctx.resolve("`a`fresh"), Ok(id("TRes3`a`fresh")));
    assert_eq!(ctx.resolve("TRes3Other`x"), Ok(id("TRes3Other`x")));
    // An existing symbol in $Context is found again, not duplicated.
    assert_eq!(ctx.resolve("fresh"), ctx.resolve("fresh"));
}

#[test]
fn short_or_full_names() {
    let shadowed = id("TRes4`Plus");
    let own = id("TRes4`own");
    let elsewhere = id("TRes4Other`x");
    let ctx4 = ctx("TRes4`", &["System`"]);
    // Mathematica: Hold[Ctx2`Sin, System`Sin, Ctx3`foo] prints as
    // Hold[Ctx2`Sin, Sin, Ctx3`foo].
    assert!(!ctx4.prints_short(shadowed));
    assert!(ctx4.prints_short(system::Plus));
    assert!(ctx4.prints_short(own));
    assert!(!ctx4.prints_short(elsewhere));

    // Mathematica: with {Ctx3`, Ctx4`} on the path, Ctx3`foo is foo and
    // Ctx4`foo stays in full.
    let (a, b) = (id("TRes5A`foo"), id("TRes5B`foo"));
    let ctx5 = ctx("TRes5`", &["TRes5A`", "TRes5B`"]);
    assert!(ctx5.prints_short(a));
    assert!(!ctx5.prints_short(b));

    // π alone reads as Pi, so a symbol named π keeps its context.
    let pi = id("TRes6`π");
    assert!(!ctx("TRes6`", &["System`"]).prints_short(pi));
    assert!(ctx("TRes6`", &["System`"]).prints_short(id("TRes6`aπ")));
}

#[test]
fn setting_contexts() {
    let mut ctx = ctx("TRes7`", &["System`"]);
    ctx.set_context("TRes7A`").unwrap();
    ctx.set_path(["TRes7B`", "System`", "System`"]).unwrap();
    assert_eq!(ctx.context(), "TRes7A`");
    assert_eq!(
        ctx.path().collect::<Vec<_>>(),
        ["TRes7B`", "System`", "System`"]
    );
    // A name that is not a context changes nothing.
    assert_eq!(ctx.set_context("bad"), Err(InvalidContext("bad".into())));
    assert!(ctx.set_path(["TRes7C`", "bad"]).is_err());
    assert_eq!(ctx.context(), "TRes7A`");
    assert_eq!(
        ctx.path().collect::<Vec<_>>(),
        ["TRes7B`", "System`", "System`"]
    );
}

#[test]
fn finding_names() {
    let ctx = ctx("TRes8`", &["System`", "TRes8A`"]);
    let in_path = id("TRes8A`x");
    let own = id("TRes8`y");
    assert_eq!(ctx.find("Sin"), Some(system::Sin));
    assert_eq!(ctx.find("x"), Some(in_path));
    assert_eq!(ctx.find("y"), Some(own));
    assert_eq!(ctx.find("`y"), Some(own));
    assert_eq!(ctx.find("TRes8A`x"), Some(in_path));
    // Nothing is created.
    for name in ["z", "`z", "TRes8B`z", "a b"] {
        assert_eq!(ctx.find(name), None, "{name}");
    }
    assert_eq!(SymbolId::lookup("TRes8`z"), None);
}
