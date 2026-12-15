// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use core::convert::Infallible;

use rtm_core::{Expr, system};
use rtm_lang::{Contexts, input_form, parse};

use super::Levels;

fn expr(text: &str) -> Expr {
    parse(text, &Contexts::default()).expect("an expression")
}

/// `e` with each part at `spec` wrapped in a list, as Mathematica's
/// `Replace[e, p_ :> {p}, spec]` gives it.
fn wrapped(e: &str, spec: &str, heads: bool) -> String {
    let levels = Levels::new(&expr(spec), heads).expect("levels");
    let mut wrap =
        |part: &Expr| Ok::<_, Infallible>(Some(Expr::normal(system::List, [part.clone()])));
    let Ok(new) = levels.map(&expr(e), &|| Ok(()), &mut wrap);
    let new = new.unwrap_or_else(|| expr(e));
    input_form(&new, &Contexts::default()).to_string()
}

#[test]
fn specifications() {
    for (spec, ok) in [
        ("1", true),
        ("{1}", true),
        ("{0, 2}", true),
        ("Infinity", true),
        ("All", true),
        ("-1", true),
        ("{-2, -1}", true),
        ("{1, Infinity}", true),
        ("x", false),
        ("{1, 2, 3}", false),
        ("1.5", false),
    ] {
        assert_eq!(Levels::new(&expr(spec), false).is_some(), ok, "{spec}");
    }
}

#[test]
fn parts() {
    // Checked against Mathematica's Replace[e, p_ :> {p}, spec, Heads -> …].
    let cases = [
        ("f[g[a], b]", "{0}", "{f[g[a], b]}"),
        ("f[g[a], b]", "1", "f[{g[a]}, {b}]"),
        ("f[g[a], b]", "{2}", "f[g[{a}], b]"),
        ("f[g[a], b]", "All", "{f[{g[{a}]}, {b}]}"),
        ("f[g[a], b]", "-1", "f[{g[{a}]}, {b}]"),
        ("f[g[a], b]", "{-1}", "f[g[{a}], {b}]"),
        ("f[g[a], b]", "{-2}", "f[{g[a]}, b]"),
        ("f[g[a], b]", "{0, -2}", "{f[{g[a]}, b]}"),
    ];
    for (e, spec, expected) in cases {
        assert_eq!(wrapped(e, spec, false), expected, "{e} at {spec}");
    }
    assert_eq!(wrapped("f[a][b]", "{1}", true), "{f[a]}[{b}]");
}

#[test]
fn visits() {
    use std::ops::ControlFlow::Continue;

    // Mathematica's Level[e, spec, Heads -> …] and Position order.
    let order = |e: &str, spec: &str, heads: bool| {
        let e = expr(e);
        let levels = Levels::new(&expr(spec), heads).expect("levels");
        let mut seen = Vec::new();
        let _ = levels.visit(&e, &|| Ok::<_, Infallible>(()), &mut |part, at| {
            let at = input_form(&super::position(&e, at), &Contexts::default()).to_string();
            seen.push(format!("{}@{at}", input_form(part, &Contexts::default())));
            Ok::<_, Infallible>(Continue::<()>(()))
        });
        seen.join(" ")
    };
    assert_eq!(
        order("f[g[a], b]", "Infinity", false),
        "a@{1, 1} g[a]@{1} b@{2}"
    );
    assert_eq!(
        order("f[g[a]]", "Infinity", true),
        "f@{0} g@{1, 0} a@{1, 1} g[a]@{1}"
    );
    let association = Expr::association([expr("x -> f[a]")]).expect("rules");
    let levels = Levels::new(&expr("{-1}"), false).expect("levels");
    let mut seen = Vec::new();
    let _ = levels.visit(&association, &|| Ok::<_, Infallible>(()), &mut |_, at| {
        seen.push(input_form(&super::position(&association, at), &Contexts::default()).to_string());
        Ok::<_, Infallible>(Continue::<()>(()))
    });
    assert_eq!(seen, ["{Key[x], 1}"]);
}

#[test]
fn deletes() {
    use super::{Step, delete};

    let show = |e: &Expr| input_form(e, &Contexts::default()).to_string();
    let e = expr("f[a, g[b, c], d]");
    let at: &[&[Step]] = &[&[Step::Arg(0)], &[Step::Arg(1), Step::Arg(1)]];
    assert_eq!(show(&delete(&e, at)), "f[g[b], d]");
    // A part's own parts go with it.
    let at: &[&[Step]] = &[&[Step::Arg(1)], &[Step::Arg(1), Step::Arg(0)]];
    assert_eq!(show(&delete(&e, at)), "f[a, d]");
    let at: &[&[Step]] = &[&[Step::Head]];
    assert_eq!(show(&delete(&e, at)), "Sequence[a, g[b, c], d]");
    // Never the whole expression.
    assert_eq!(show(&delete(&e, &[&[]])), "f[a, g[b, c], d]");
}
