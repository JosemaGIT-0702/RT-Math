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
    let Ok(new) = levels.map(&expr(e), &mut wrap);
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
