// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `TeXForm` tests: Mathematica's TeX for each form, the differences, and
//! properties of the text on random expressions.

use std::fmt::Write as _;

use proptest::prelude::*;
use proptest::strategy::ValueTree;
use rtm_num::Rational;

use super::*;
use crate::parser::parse;

fn tex(src: &str) -> String {
    let ctx = Contexts::default();
    let e = parse(src, &ctx).unwrap_or_else(|e| panic!("{src}: {e}"));
    tex_form(&e, &ctx).to_string()
}

fn tex_of(e: &Expr) -> String {
    tex_form(e, &Contexts::default()).to_string()
}

/// The TeX tokens of `text` without the spaces TeX ignores: spaces count
/// only inside `\text{...}` (outside `$...$`), and there as one.
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    // Brace depths at which `\text{` groups end; whether inside `$` there.
    let mut text_groups: Vec<usize> = Vec::new();
    let mut depth = 0;
    let mut math_in_text = false;
    let mut text_follows = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let mut j = i + 1;
                if chars.get(j).is_some_and(char::is_ascii_alphabetic) {
                    while chars.get(j).is_some_and(char::is_ascii_alphabetic) {
                        j += 1;
                    }
                    let word: String = chars[i..j].iter().collect();
                    text_follows = word == "\\text" || word == "\\texttt";
                    out.push(word);
                    i = j;
                    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                        i += 1;
                    }
                    continue;
                }
                out.push(chars[i..=j.min(chars.len() - 1)].iter().collect());
                i = j + 1;
                continue;
            }
            '{' => {
                depth += 1;
                if std::mem::take(&mut text_follows) {
                    text_groups.push(depth);
                }
            }
            '}' => {
                if text_groups.last() == Some(&depth) {
                    text_groups.pop();
                }
                depth -= 1;
            }
            '$' => math_in_text = !math_in_text,
            c if c.is_whitespace() => {
                while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                    i += 1;
                }
                if !text_groups.is_empty() && !math_in_text {
                    out.push(" ".to_owned());
                }
                continue;
            }
            _ => {}
        }
        out.push(c.to_string());
        i += 1;
    }
    out
}

#[test]
fn tokens_ignore_only_spaces_tex_ignores() {
    assert_eq!(tokens(r"\pi  r^2"), tokens(r"\pi r^2"));
    assert_eq!(tokens(r"| x|"), tokens("|x|"));
    assert_ne!(tokens(r"2\ 3"), tokens("2 3"));
    assert_ne!(tokens(r"\text{a b}"), tokens(r"\text{ab}"));
    assert_eq!(tokens(r"\text{a$\alpha $b}"), tokens(r"\text{a$\alpha$b}"));
}

/// Inputs, our text and Mathematica's `TeXForm` of the same unevaluated
/// input (checked 2026-12-11): the same TeX apart from spaces TeX ignores.
const MATHEMATICA: &[(&str, &str, &str)] = &[
    (r#"a - 2 b"#, r#"a-2 b"#, r#"a-2 b"#),
    (r#"x^2 + 1"#, r#"x^2+1"#, r#"x^2+1"#),
    (r#"a/b"#, r#"\frac{a}{b}"#, r#"\frac{a}{b}"#),
    (
        r#"(a + b)/(c d)"#,
        r#"\frac{a+b}{c d}"#,
        r#"\frac{a+b}{c d}"#,
    ),
    (r#"x^(-1)"#, r#"\frac{1}{x}"#, r#"\frac{1}{x}"#),
    (r#"Sqrt[x]"#, r#"\sqrt{x}"#, r#"\sqrt{x}"#),
    (r#"x^(1/3)"#, r#"\sqrt[3]{x}"#, r#"\sqrt[3]{x}"#),
    (r#"f[x, y]"#, r#"f(x,y)"#, r#"f(x,y)"#),
    (r#"Pi r^2"#, r#"\pi r^2"#, r#"\pi  r^2"#),
    (r#"{a, b}"#, r#"\{a,b\}"#, r#"\{a,b\}"#),
    (r#""a string""#, r#"\text{a string}"#, r#"\text{a string}"#),
    (r#"1.5"#, r#"1.5"#, r#"1.5"#),
    (r#"1/3"#, r#"\frac{1}{3}"#, r#"\frac{1}{3}"#),
    (r#"Times[-1, a, b]"#, r#"-a b"#, r#"-a b"#),
    (r#"a*b*c"#, r#"a b c"#, r#"a b c"#),
    (r#"2 x"#, r#"2 x"#, r#"2 x"#),
    (r#"2*3"#, r#"2\ 3"#, r#"2\ 3"#),
    (r#"x^y^z"#, r#"x^{y^z}"#, r#"x^{y^z}"#),
    (
        r#"(x^y)^z"#,
        r#"\left(x^y\right)^z"#,
        r#"\left(x^y\right)^z"#,
    ),
    (r#"I"#, r#"i"#, r#"i"#),
    (r#"Infinity"#, r#"\infty"#, r#"\infty"#),
    (r#"a b/c"#, r#"\frac{a b}{c}"#, r#"\frac{a b}{c}"#),
    (r#"1.5*^20"#, r#"1.5\times 10^{20}"#, r#"1.5\times 10^{20}"#),
    (
        r#"f[x/y]"#,
        r#"f\left(\frac{x}{y}\right)"#,
        r#"f\left(\frac{x}{y}\right)"#,
    ),
    (r#"(a + b) c"#, r#"(a+b) c"#, r#"(a+b) c"#),
    (r#"(a + b)^2"#, r#"(a+b)^2"#, r#"(a+b)^2"#),
    (
        r#"Sqrt[x/y]"#,
        r#"\sqrt{\frac{x}{y}}"#,
        r#"\sqrt{\frac{x}{y}}"#,
    ),
    (
        r#"(x/y)^2"#,
        r#"\left(\frac{x}{y}\right)^2"#,
        r#"\left(\frac{x}{y}\right)^2"#,
    ),
    (r#"f[x]^2"#, r#"f(x)^2"#, r#"f(x)^2"#),
    (r#"-1/3"#, r#"-\frac{1}{3}"#, r#"-\frac{1}{3}"#),
    (r#"2/3 x"#, r#"\frac{2 x}{3}"#, r#"\frac{2 x}{3}"#),
    (r#"a - b/c"#, r#"a-\frac{b}{c}"#, r#"a-\frac{b}{c}"#),
    (r#"x^-2"#, r#"\frac{1}{x^2}"#, r#"\frac{1}{x^2}"#),
    (r#"a^(b + c)"#, r#"a^{b+c}"#, r#"a^{b+c}"#),
    (r#"a^(1/2)"#, r#"\sqrt{a}"#, r#"\sqrt{a}"#),
    (r#"x^0.5"#, r#"x^{0.5}"#, r#"x^{0.5}"#),
    (r#"E"#, r#"e"#, r#"e"#),
    (r#"°"#, r#"{}^{\circ}"#, r#"{}^{\circ}"#),
    (r#"a b^-1 c^-2"#, r#"\frac{a}{b c^2}"#, r#"\frac{a}{b c^2}"#),
    (r#"g[f][x]"#, r#"g(f)(x)"#, r#"g(f)(x)"#),
    (r#"1 - x"#, r#"1-x"#, r#"1-x"#),
    (r#"a + (-b)"#, r#"a-b"#, r#"a-b"#),
    (r#"a + -2 b"#, r#"a-2 b"#, r#"a-2 b"#),
    (r#"a - (b - c)"#, r#"a-(b-c)"#, r#"a-(b-c)"#),
    (r#"-x^2"#, r#"-x^2"#, r#"-x^2"#),
    (r#"(-x)^2"#, r#"(-x)^2"#, r#"(-x)^2"#),
    (r#"(-2)^x"#, r#"(-2)^x"#, r#"(-2)^x"#),
    (
        r#"12345678901234567890"#,
        r#"12345678901234567890"#,
        r#"12345678901234567890"#,
    ),
    (r#"0.1"#, r#"0.1"#, r#"0.1"#),
    (r#"mu[1]"#, r#"\mu(1)"#, r#"\mu (1)"#),
    (r#"f[]"#, r#"f()"#, r#"f()"#),
    (r#"a[b][c]"#, r#"a(b)(c)"#, r#"a(b)(c)"#),
    (r#"Times[x, 2]"#, r#"x 2"#, r#"x 2"#),
    (r#"Times[-1, a + b]"#, r#"-(a+b)"#, r#"-(a+b)"#),
    (r#"Times[-2, a]"#, r#"-2 a"#, r#"-2 a"#),
    (r#"Times[a, -2]"#, r#"a (-2)"#, r#"a (-2)"#),
    (r#"Times[-1, 2]"#, r#"-2"#, r#"-2"#),
    (r#"Times[2, -3]"#, r#"2 (-3)"#, r#"2 (-3)"#),
    (
        r#"a + Times[-1/3, b]"#,
        r#"a-\frac{b}{3}"#,
        r#"a-\frac{b}{3}"#,
    ),
    (r#"a - 1.5 x"#, r#"a-1.5 x"#, r#"a-1.5 x"#),
    (
        r#"Times[1/2, a + b]"#,
        r#"\frac{a+b}{2}"#,
        r#"\frac{a+b}{2}"#,
    ),
    (
        r#"Times[-1, Power[x, -1]]"#,
        r#"-\frac{1}{x}"#,
        r#"-\frac{1}{x}"#,
    ),
    (
        r#"x^(-1/2)"#,
        r#"\frac{1}{\sqrt{x}}"#,
        r#"\frac{1}{\sqrt{x}}"#,
    ),
    (r#"x^(2/3)"#, r#"x^{2/3}"#, r#"x^{2/3}"#),
    (
        r#"x^(-1/3)"#,
        r#"\frac{1}{\sqrt[3]{x}}"#,
        r#"\frac{1}{\sqrt[3]{x}}"#,
    ),
    (r#"x^(-2/3)"#, r#"x^{-2/3}"#, r#"x^{-2/3}"#),
    (r#"a^12"#, r#"a^{12}"#, r#"a^{12}"#),
    (
        r#"a^(-1.5)"#,
        r#"\frac{1}{a^{1.5}}"#,
        r#"\frac{1}{a^{1.5}}"#,
    ),
    (r#"(a + b)^c"#, r#"(a+b)^c"#, r#"(a+b)^c"#),
    (r#"(a b)^c"#, r#"(a b)^c"#, r#"(a b)^c"#),
    (r#"(-1)^n"#, r#"(-1)^n"#, r#"(-1)^n"#),
    (r#"x^(y z)"#, r#"x^{y z}"#, r#"x^{y z}"#),
    (r#"x^(a/b)"#, r#"x^{a/b}"#, r#"x^{a/b}"#),
    (r#"E^(x^2)"#, r#"e^{x^2}"#, r#"e^{x^2}"#),
    (r#"E^(-x)"#, r#"e^{-x}"#, r#"e^{-x}"#),
    (r#"Sqrt[x]^2"#, r#"\sqrt{x}^2"#, r#"\sqrt{x}^2"#),
    (r#"Sqrt[a + b]"#, r#"\sqrt{a+b}"#, r#"\sqrt{a+b}"#),
    (
        r#"(x^2)^3"#,
        r#"\left(x^2\right)^3"#,
        r#"\left(x^2\right)^3"#,
    ),
    (
        r#"(1/2)^x"#,
        r#"\left(\frac{1}{2}\right)^x"#,
        r#"\left(\frac{1}{2}\right)^x"#,
    ),
    (r#"2^(1/2)"#, r#"\sqrt{2}"#, r#"\sqrt{2}"#),
    (r#"-3"#, r#"-3"#, r#"-3"#),
    (r#"-1.5"#, r#"-1.5"#, r#"-1.5"#),
    (r#"{}"#, r#"\{\}"#, r#"\{\}"#),
    (
        r#"{{1, 2}, {3}}"#,
        r#"\{\{1,2\},\{3\}\}"#,
        r#"\{\{1,2\},\{3\}\}"#,
    ),
    (r#"{{}}"#, r#"\{\{\}\}"#, r#"\{\{\}\}"#),
    (r#"f[x][y]"#, r#"f(x)(y)"#, r#"f(x)(y)"#),
    (r#"(a + b)[x]"#, r#"(a+b)(x)"#, r#"(a+b)(x)"#),
    (r#"f[{a}]"#, r#"f(\{a\})"#, r#"f(\{a\})"#),
    (r#""s"[x]"#, r#"\text{s}(x)"#, r#"\text{s}(x)"#),
    (
        r#"f[Sqrt[x]]"#,
        r#"f\left(\sqrt{x}\right)"#,
        r#"f\left(\sqrt{x}\right)"#,
    ),
    (r#"f[x^2]"#, r#"f\left(x^2\right)"#, r#"f\left(x^2\right)"#),
    (
        r#"(a/b + c) d"#,
        r#"\left(\frac{a}{b}+c\right) d"#,
        r#"\left(\frac{a}{b}+c\right) d"#,
    ),
    (r#"f[a, b]^2"#, r#"f(a,b)^2"#, r#"f(a,b)^2"#),
    (
        r#"Sqrt[x/y]^2"#,
        r#"\sqrt{\frac{x}{y}}^2"#,
        r#"\sqrt{\frac{x}{y}}^2"#,
    ),
    (
        r#"x^(1/(a + b))"#,
        r#"x^{\frac{1}{a+b}}"#,
        r#"x^{\frac{1}{a+b}}"#,
    ),
    (
        r#"x^(a/(b c))"#,
        r#"x^{\frac{a}{b c}}"#,
        r#"x^{\frac{a}{b c}}"#,
    ),
    (r#"E^(-x/2)"#, r#"e^{-\frac{x}{2}}"#, r#"e^{-\frac{x}{2}}"#),
    (r#"x^(1/n)"#, r#"x^{1/n}"#, r#"x^{1/n}"#),
    (r#"x^(-1/n)"#, r#"x^{-1/n}"#, r#"x^{-1/n}"#),
    (
        r#"x^(1/2 + a)"#,
        r#"x^{\frac{1}{2}+a}"#,
        r#"x^{\frac{1}{2}+a}"#,
    ),
    (r#"x^(x^(1/2))"#, r#"x^{\sqrt{x}}"#, r#"x^{\sqrt{x}}"#),
    (
        r#"x^(1/x^2)"#,
        r#"x^{\frac{1}{x^2}}"#,
        r#"x^{\frac{1}{x^2}}"#,
    ),
    (
        r#"x^((a + b)/c)"#,
        r#"x^{\frac{a+b}{c}}"#,
        r#"x^{\frac{a+b}{c}}"#,
    ),
    (
        r#"x^(2/3 a)"#,
        r#"x^{\frac{2 a}{3}}"#,
        r#"x^{\frac{2 a}{3}}"#,
    ),
    (
        r#"{a/b}"#,
        r#"\left\{\frac{a}{b}\right\}"#,
        r#"\left\{\frac{a}{b}\right\}"#,
    ),
    (
        r#"{a, Sqrt[b]}"#,
        r#"\left\{a,\sqrt{b}\right\}"#,
        r#"\left\{a,\sqrt{b}\right\}"#,
    ),
    (
        r#"f[x, y/z]"#,
        r#"f\left(x,\frac{y}{z}\right)"#,
        r#"f\left(x,\frac{y}{z}\right)"#,
    ),
    (
        r#"(a + b^2) c"#,
        r#"\left(a+b^2\right) c"#,
        r#"\left(a+b^2\right) c"#,
    ),
    (
        r#"(a + Sqrt[b]) c"#,
        r#"\left(a+\sqrt{b}\right) c"#,
        r#"\left(a+\sqrt{b}\right) c"#,
    ),
    (r#"(a + f[b]) c"#, r#"(a+f(b)) c"#, r#"(a+f(b)) c"#),
    (
        r#"(a + f[x/y]) c"#,
        r#"\left(a+f\left(\frac{x}{y}\right)\right) c"#,
        r#"\left(a+f\left(\frac{x}{y}\right)\right) c"#,
    ),
    (
        r#"-(a/b + c)"#,
        r#"-\left(\frac{a}{b}+c\right)"#,
        r#"-\left(\frac{a}{b}+c\right)"#,
    ),
    (r#"-a + b"#, r#"-a+b"#, r#"-a+b"#),
    (r#"a - b c"#, r#"a-b c"#, r#"a-b c"#),
    (r#"a - (b + c)"#, r#"a-(b+c)"#, r#"a-(b+c)"#),
    (r#"a + -2.5"#, r#"a-2.5"#, r#"a-2.5"#),
    (r#"Times[a, 1/2]"#, r#"\frac{a}{2}"#, r#"\frac{a}{2}"#),
    (r#"Times[x, 2, y]"#, r#"x 2 y"#, r#"x 2 y"#),
    (r#"Times[2, Sqrt[2]]"#, r#"2 \sqrt{2}"#, r#"2 \sqrt{2}"#),
    (r#"Times[a, Plus[b, c]]"#, r#"a (b+c)"#, r#"a (b+c)"#),
    (r#"(a + b) (c + d)"#, r#"(a+b) (c+d)"#, r#"(a+b) (c+d)"#),
    (r#"I x"#, r#"i x"#, r#"i x"#),
    (r#"-I"#, r#"-i"#, r#"-i"#),
    (r#"2 3^(1/2)"#, r#"2 \sqrt{3}"#, r#"2 \sqrt{3}"#),
    (
        r#"1/2 Sqrt[x]"#,
        r#"\frac{\sqrt{x}}{2}"#,
        r#"\frac{\sqrt{x}}{2}"#,
    ),
    (
        r#"x/2^(1/2)"#,
        r#"\frac{x}{\sqrt{2}}"#,
        r#"\frac{x}{\sqrt{2}}"#,
    ),
    (r#"2*3*4"#, r#"2\ 3\ 4"#, r#"2\ 3\ 4"#),
    (r#"2*3^x"#, r#"2\ 3^x"#, r#"2\ 3^x"#),
    (r#"x/(3*5)"#, r#"\frac{x}{3\ 5}"#, r#"\frac{x}{3\ 5}"#),
    (r#"(2*3)/x"#, r#"\frac{2\ 3}{x}"#, r#"\frac{2\ 3}{x}"#),
    (r#"1/(2*3)"#, r#"\frac{1}{2\ 3}"#, r#"\frac{1}{2\ 3}"#),
    (r#"a f[x]"#, r#"a f(x)"#, r#"a f(x)"#),
    (r#"f[x] g[x]"#, r#"f(x) g(x)"#, r#"f(x) g(x)"#),
    (r#"-Sqrt[x]"#, r#"-\sqrt{x}"#, r#"-\sqrt{x}"#),
    (r#"1.5 x/y"#, r#"\frac{1.5 x}{y}"#, r#"\frac{1.5 x}{y}"#),
    (r#"-1.5 x"#, r#"-1.5 x"#, r#"-1.5 x"#),
    (r#"3 (-x)"#, r#"3 (-x)"#, r#"3 (-x)"#),
    (r#"a (-b)"#, r#"a (-b)"#, r#"a (-b)"#),
    (r#"Infinity x"#, r#"\infty x"#, r#"\infty  x"#),
    (r#"Pi x"#, r#"\pi x"#, r#"\pi  x"#),
    (r#"x Pi"#, r#"x \pi"#, r#"x \pi"#),
    (r#"E x"#, r#"e x"#, r#"e x"#),
    (r#"° 30"#, r#"{}^{\circ} 30"#, r#"{}^{\circ} 30"#),
    (r#"30 °"#, r#"30 {}^{\circ}"#, r#"30 {}^{\circ}"#),
    (
        r#"Times[x, Power[y, -1.5]]"#,
        r#"\frac{x}{y^{1.5}}"#,
        r#"\frac{x}{y^{1.5}}"#,
    ),
    (r#"Times[x, Power[y, -a]]"#, r#"x y^{-a}"#, r#"x y^{-a}"#),
    (
        r#"Times[x, Power[y, -2/3]]"#,
        r#"x y^{-2/3}"#,
        r#"x y^{-2/3}"#,
    ),
    (
        r#"Times[x, Power[y, -2]]"#,
        r#"\frac{x}{y^2}"#,
        r#"\frac{x}{y^2}"#,
    ),
    (r#"x/(y + z)"#, r#"\frac{x}{y+z}"#, r#"\frac{x}{y+z}"#),
    (
        r#"x^(a b/c)"#,
        r#"x^{\frac{a b}{c}}"#,
        r#"x^{\frac{a b}{c}}"#,
    ),
    (r#"x^(2/n)"#, r#"x^{2/n}"#, r#"x^{2/n}"#),
    (r#"x^(Pi/2)"#, r#"x^{\pi/2}"#, r#"x^{\pi /2}"#),
    (
        r#"x^(1/(2 n))"#,
        r#"x^{\frac{1}{2 n}}"#,
        r#"x^{\frac{1}{2 n}}"#,
    ),
    (r#"x^(-a/b)"#, r#"x^{-\frac{a}{b}}"#, r#"x^{-\frac{a}{b}}"#),
    (r#"x^(3/2)"#, r#"x^{3/2}"#, r#"x^{3/2}"#),
    (r#"(x^(1/2))^3"#, r#"\sqrt{x}^3"#, r#"\sqrt{x}^3"#),
    (
        r#"E^(I Pi/4)"#,
        r#"e^{\frac{i \pi}{4}}"#,
        r#"e^{\frac{i \pi }{4}}"#,
    ),
    (r#"x^(a/2)"#, r#"x^{a/2}"#, r#"x^{a/2}"#),
    (r#"x^(1.5/n)"#, r#"x^{1.5/n}"#, r#"x^{1.5/n}"#),
    (
        r#"x^(a^2/b)"#,
        r#"x^{\frac{a^2}{b}}"#,
        r#"x^{\frac{a^2}{b}}"#,
    ),
    (
        r#"x^(f[a]/b)"#,
        r#"x^{\frac{f(a)}{b}}"#,
        r#"x^{\frac{f(a)}{b}}"#,
    ),
    (r#"0.00001"#, r#"0.00001"#, r#"0.00001"#),
    (
        r#"1.5`30"#,
        r#"1.50000000000000000000000000000"#,
        r#"1.50000000000000000000000000000"#,
    ),
    (
        r#"2.`20"#,
        r#"2.0000000000000000000"#,
        r#"2.0000000000000000000"#,
    ),
    (
        r#"1.5`30*^40"#,
        r#"1.50000000000000000000000000000\times 10^{40}"#,
        r#"1.50000000000000000000000000000\times 10^{40}"#,
    ),
    (r#"-2.5*^7"#, r#"-2.5\times 10^7"#, r#"-2.5\times 10^7"#),
    (r#"100."#, r#"100."#, r#"100."#),
    (r#"1.*^6"#, r#"1.\times 10^6"#, r#"1.\times 10^6"#),
    (r#"0.1`3"#, r#"0.100"#, r#"0.100"#),
    (
        r#"Times[a, 1.5*^20]"#,
        r#"a 1.5\times 10^{20}"#,
        r#"a 1.5\times 10^{20}"#,
    ),
    (r#"Times[-1, 2, a]"#, r#"-2 a"#, r#"-2 a"#),
    (r#"Times[1, x]"#, r#"1 x"#, r#"1 x"#),
    (r#"x^Pi"#, r#"x^{\pi}"#, r#"x^{\pi }"#),
    (r#"x^α"#, r#"x^{\alpha}"#, r#"x^{\alpha }"#),
    (r#"x^(-1)^2"#, r#"x^{(-1)^2}"#, r#"x^{(-1)^2}"#),
    (r#"x^2^3"#, r#"x^{2^3}"#, r#"x^{2^3}"#),
    (r#"Plus[-a, -b]"#, r#"-a-b"#, r#"-a-b"#),
    (
        r#"Plus[Times[-1, a], Times[-2, b], -3]"#,
        r#"-a-2 b-3"#,
        r#"-a-2 b-3"#,
    ),
    (r#"-(-a)"#, r#"-(-a)"#, r#"-(-a)"#),
    (r#"Times[-1, -2]"#, r#"-(-2)"#, r#"-(-2)"#),
    (r#"Times[-1, -2.5]"#, r#"-(-2.5)"#, r#"-(-2.5)"#),
    (r#"Times[-1, Power[x, 2]]"#, r#"-x^2"#, r#"-x^2"#),
    (r#"f[-1]"#, r#"f(-1)"#, r#"f(-1)"#),
    (r#"{-1, -a}"#, r#"\{-1,-a\}"#, r#"\{-1,-a\}"#),
    (r#"a^b^c^d"#, r#"a^{b^{c^d}}"#, r#"a^{b^{c^d}}"#),
    (
        r#"x^(1/2)^2"#,
        r#"x^{\left(\frac{1}{2}\right)^2}"#,
        r#"x^{\left(\frac{1}{2}\right)^2}"#,
    ),
    (
        r#"Times[Power[x, -1], Power[y, -1]]"#,
        r#"\frac{1}{x y}"#,
        r#"\frac{1}{x y}"#,
    ),
    (
        r#"Times[-1, Power[x, -1/2]]"#,
        r#"-\frac{1}{\sqrt{x}}"#,
        r#"-\frac{1}{\sqrt{x}}"#,
    ),
    (
        r#"Times[3, Power[x, -1/2]]"#,
        r#"3 \frac{1}{\sqrt{x}}"#,
        r#"3 \frac{1}{\sqrt{x}}"#,
    ),
    (r#"alpha"#, r#"\alpha"#, r#"\alpha"#),
    (r#"omega"#, r#"\omega"#, r#"\omega"#),
    (r#"epsilon"#, r#"\epsilon"#, r#"\epsilon"#),
    (r#"pi"#, r#"\pi"#, r#"\pi"#),
    (r#"omicron"#, r#"o"#, r#"o"#),
    (r#"ϵ"#, r#"\epsilon"#, r#"\epsilon"#),
    (r#"ε"#, r#"\varepsilon"#, r#"\varepsilon"#),
    (r#"ϕ"#, r#"\phi"#, r#"\phi"#),
    (r#"φ"#, r#"\varphi"#, r#"\varphi"#),
    (r#"Α"#, r#"A"#, r#"A"#),
    (r#"ϒ"#, r#"\varUpsilon"#, r#"\varUpsilon"#),
    (r#"x["a"]"#, r#"x(\text{a})"#, r#"x(\text{a})"#),
    (r#""a  b""#, r#"\text{a  b}"#, r#"\text{a  b}"#),
    (r#""""#, r#"\text{}"#, r#"\text{}"#),
    (
        r#""a\nb""#,
        r#"\text{a$\backslash$nb}"#,
        r#"\text{a$\backslash $nb}"#,
    ),
    (
        r#"x^(-1/3) y"#,
        r#"\frac{1}{\sqrt[3]{x}} y"#,
        r#"\frac{1}{\sqrt[3]{x}} y"#,
    ),
    (r#"a + 3 (-x)"#, r#"a+3 (-x)"#, r#"a+3 (-x)"#),
    (r#"Times[-1, Times[-1, a]]"#, r#"-(-a)"#, r#"-(-a)"#),
    (r#"1/2 1/x"#, r#"\frac{1}{2 x}"#, r#"\frac{1}{2 x}"#),
    (r#"-2/3 a"#, r#"-\frac{2 a}{3}"#, r#"-\frac{2 a}{3}"#),
    (
        r#"Sqrt[2] x/2"#,
        r#"\frac{\sqrt{2} x}{2}"#,
        r#"\frac{\sqrt{2} x}{2}"#,
    ),
    (r#"(a + b)/2"#, r#"\frac{a+b}{2}"#, r#"\frac{a+b}{2}"#),
    (
        r#"{a, {b/c}}"#,
        r#"\left\{a,\left\{\frac{b}{c}\right\}\right\}"#,
        r#"\left\{a,\left\{\frac{b}{c}\right\}\right\}"#,
    ),
    (
        r#"f[x][y/z]"#,
        r#"f(x)\left(\frac{y}{z}\right)"#,
        r#"f(x)\left(\frac{y}{z}\right)"#,
    ),
    (r#"x^-a"#, r#"x^{-a}"#, r#"x^{-a}"#),
    (
        r#"Times[a, Power[b, -1], c]"#,
        r#"\frac{a c}{b}"#,
        r#"\frac{a c}{b}"#,
    ),
    (r#"2^-1"#, r#"\frac{1}{2}"#, r#"\frac{1}{2}"#),
    (
        r#"a b c/(d e f)"#,
        r#"\frac{a b c}{d e f}"#,
        r#"\frac{a b c}{d e f}"#,
    ),
    (r#"-x/y"#, r#"-\frac{x}{y}"#, r#"-\frac{x}{y}"#),
    (r#"a/-b"#, r#"-\frac{a}{b}"#, r#"-\frac{a}{b}"#),
    (r#"E^(I Pi)"#, r#"e^{i \pi}"#, r#"e^{i \pi }"#),
    (r#"x^2 y^3 z"#, r#"x^2 y^3 z"#, r#"x^2 y^3 z"#),
];

/// Where the text differs from Mathematica's on purpose (RFC 0002,
/// `TeXForm`): input, our text, Mathematica's.
const DEVIATIONS: &[(&str, &str, &str)] = &[
    // Multi-letter names are `\mathit` (Mathematica: `\text`).
    (
        r#"alpha + xy"#,
        r#"\alpha+\mathit{xy}"#,
        r#"\alpha +\text{xy}"#,
    ),
    (
        r#"xy + xyz"#,
        r#"\mathit{xy}+\mathit{xyz}"#,
        r#"\text{xy}+\text{xyz}"#,
    ),
    (
        r#"x1 + xMu + α1 + Ω + a$b"#,
        r#"\mathit{x1}+\mathit{xMu}+\mathit{\alpha1}+\Omega+\mathit{a\$b}"#,
        r#"\text{x1}+\text{xMu}+\text{$\alpha $1}+\Omega +\text{a$\$$b}"#,
    ),
    (r#"Foo[x]"#, r#"\mathit{Foo}(x)"#, r#"\text{Foo}(x)"#),
    (r#"foo[x]"#, r#"\mathit{foo}(x)"#, r#"\text{foo}(x)"#),
    (r#"x^xy"#, r#"x^{\mathit{xy}}"#, r#"x^{\text{xy}}"#),
    (r#"Omega"#, r#"\mathit{Omega}"#, r#"\text{Omega}"#),
    (
        r#"varepsilon"#,
        r#"\mathit{varepsilon}"#,
        r#"\text{varepsilon}"#,
    ),
    (r#"mu2"#, r#"\mathit{mu2}"#, r#"\text{mu2}"#),
    (r#"αβ"#, r#"\mathit{\alpha\beta}"#, r#"\alpha \beta"#),
    (r#"αx"#, r#"\mathit{\alpha x}"#, r#"\text{$\alpha $x}"#),
    (r#"xα"#, r#"\mathit{x\alpha}"#, r#"\text{x$\alpha $}"#),
    (
        r#"a`x"#,
        r#"\mathit{a\grave{}x}"#,
        r#"\text{a$\grave{ }$x}"#,
    ),
    (r#"$x"#, r#"\mathit{\$x}"#, r#"\text{$\$$x}"#),
    (r#"x$1"#, r#"\mathit{x\$1}"#, r#"\text{x$\$$1}"#),
    // ``System` `` names are `\mathrm` (Mathematica: `\text`).
    (r#"Hold[x]"#, r#"\mathrm{Hold}[x]"#, r#"\text{Hold}[x]"#),
    (r#"Times[a]"#, r#"\mathrm{Times}[a]"#, r#"\text{Times}[a]"#),
    (
        r#"Power[a, b, c]"#,
        r#"\mathrm{Power}[a,b,c]"#,
        r#"\text{Power}[a,b,c]"#,
    ),
    (r#"Plus[]"#, r#"\mathrm{Plus}[]"#, r#"\text{Plus}[]"#),
    (r#"True"#, r#"\mathrm{True}"#, r#"\text{True}"#),
    (r#"Null"#, r#"\mathrm{Null}"#, r#"\text{Null}"#),
    (
        r#"Hold[x/y]"#,
        r#"\mathrm{Hold}\left[\frac{x}{y}\right]"#,
        r#"\text{Hold}\left[\frac{x}{y}\right]"#,
    ),
    // Deviation 13: nested `Flat` heads print flattened.
    (r#"Plus[Plus[a, b], c]"#, r#"a+b+c"#, r#"(a+b)+c"#),
    // Matrices on one line, without the final `\\`.
    (
        r#"{{1, 2}, {3, 4}}"#,
        r#"\left(\begin{array}{cc} 1 & 2 \\ 3 & 4 \end{array}\right)"#,
        "\\left(\n\\begin{array}{cc}\n 1 & 2 \\\\\n 3 & 4 \\\\\n\\end{array}\n\\right)",
    ),
    (
        r#"{{a}}"#,
        r#"\left(\begin{array}{c} a \end{array}\right)"#,
        "\\left(\n\\begin{array}{c}\n a \\\\\n\\end{array}\n\\right)",
    ),
    (
        r#"{{a, b}}"#,
        r#"\left(\begin{array}{cc} a & b \end{array}\right)"#,
        "\\left(\n\\begin{array}{cc}\n a & b \\\\\n\\end{array}\n\\right)",
    ),
    (
        r#"{{{1}}}"#,
        r#"\left(\begin{array}{c} \{1\} \end{array}\right)"#,
        "\\left(\n\\begin{array}{c}\n \\{1\\} \\\\\n\\end{array}\n\\right)",
    ),
    (
        r#"{{a/b, 1}, {2, 3}}"#,
        r#"\left(\begin{array}{cc} \frac{a}{b} & 1 \\ 2 & 3 \end{array}\right)"#,
        "\\left(\n\\begin{array}{cc}\n \\frac{a}{b} & 1 \\\\\n 2 & 3 \\\\\n\\end{array}\n\\right)",
    ),
    // Machine reals keep every digit (Mathematica: six).
    (r#"3.141592653589793"#, r#"3.141592653589793"#, r#"3.14159"#),
    (r#"123456.7"#, r#"123456.7"#, r#"123457."#),
    // Mathematica's text typesets as something else, or not at all.
    (r#"Times[2, 3.5]"#, r#"2\ 3.5"#, r#"2 3.5"#),
    (r#"2.5*10^3"#, r#"2.5\ 10^3"#, r#"2.5 10^3"#),
    (
        r#"1.5*^-20"#,
        r#"1.5\times 10^{-20}"#,
        r#"\text{1.5$\grave{ }$*${}^{\wedge}$-20}"#,
    ),
    (
        r#"(1.5*^20)^2"#,
        r#"\left(1.5\times 10^{20}\right)^2"#,
        r#"1.5\times 10^{20}^2"#,
    ),
    (
        r#"1.*^-6"#,
        r#"1.\times 10^{-6}"#,
        r#"\text{1.$\grave{ }$*${}^{\wedge}$-6}"#,
    ),
    (r#"ϟ"#, r#"ϟ"#, r#"\mathsym{\koppa}"#),
    // Strings: text-mode escapes, and each character once (Mathematica writes a backslash as its escape, `\\`).
    (
        r#""a_b$%#&{}~^\\""#,
        r#"\text{a\_b\$\%\#\&\{\}$\sim{}^{\wedge}\backslash$}"#,
        r#"\text{a$\_$b$\$\%\#\&\{\}\sim {}^{\wedge}\backslash \texttt{"}$}"#,
    ),
    (
        r#""αé""#,
        r#"\text{$\alpha$é}"#,
        r#"\text{$\alpha ${\' e}}"#,
    ),
    (
        r#""a\"b""#,
        r#"\text{a\texttt{"}b}"#,
        r#"\text{a$\texttt{"}$b}"#,
    ),
    (
        r#""a\\b""#,
        r#"\text{a$\backslash$b}"#,
        r#"\text{a$\backslash \backslash $b}"#,
    ),
];

#[test]
fn forms_typeset_as_in_mathematica() {
    for &(src, expected, mathematica) in MATHEMATICA {
        assert_eq!(tex(src), expected, "{src}");
        assert_eq!(tokens(expected), tokens(mathematica), "{src}");
    }
}

#[test]
fn deviations() {
    for &(src, expected, mathematica) in DEVIATIONS {
        assert_eq!(tex(src), expected, "{src}");
        assert_ne!(tokens(expected), tokens(mathematica), "{src}");
    }
}

#[test]
fn names() {
    let symbol = |name| Expr::symbol(SymbolId::intern(name).unwrap());
    // A name that would read as another symbol is written in full.
    assert_eq!(
        tex_of(&symbol("Global`Plus")),
        r"\mathit{Global\grave{}Plus}"
    );
    assert_eq!(tex_of(&symbol("Global`x")), "x");
    assert_eq!(tex_of(&symbol("TexTest`x")), r"\mathit{TexTest\grave{}x}");
    // One-letter `System` names are upright too.
    assert_eq!(tex_of(&symbol("System`D")), r"\mathrm{D}");
    // `\alpha` before a letter keeps its space; `$` is escaped.
    assert_eq!(tex_of(&symbol("Global`αb$")), r"\mathit{\alpha b\$}");
    // A short name that is a lowercase Greek name, but only in full.
    assert_eq!(tex_of(&symbol("Global`pi")), r"\pi");
    assert_eq!(tex_of(&symbol("Global`omicron")), "o");
}

#[test]
fn spaces_where_tex_needs_them() {
    // After a command made of letters, before a letter.
    assert_eq!(tex("Pi r"), r"\pi r");
    assert_eq!(tex("Infinity x"), r"\infty x");
    assert_eq!(tex("Pi (a + b)"), r"\pi (a+b)");
    // Between digits of two factors.
    assert_eq!(tex("2*3*4"), r"2\ 3\ 4");
    assert_eq!(tex("1.5*2."), r"1.5\ 2.");
    assert_eq!(tex("x*2*3.5"), r"x 2\ 3.5");
    assert!(ends_with_control_word(r"a\pi"));
    assert!(!ends_with_control_word(r"\\pi"));
    assert!(!ends_with_control_word(r"\,"));
    assert!(!ends_with_control_word("pi"));
    assert!(ends_with_control_word(r"\\\alpha"));
}

#[test]
fn writer_spaces_commands_from_letters() {
    let mut w = Writer::default();
    for text in [r"\pi", "r", r"\to", r"\{", "b", "2"] {
        w.text(text);
    }
    w.space();
    w.text("3");
    assert_eq!(w.finish(), r"\pi r\to\{b2\ 3");
}

#[test]
fn rational_numbers() {
    // Numbers, rather than the `Times[n, Power[d, -1]]` the parser reads.
    let x = || Expr::symbol(SymbolId::intern("Global`x").unwrap());
    let q = |n: i64, d: i64| Expr::number(Number::from(Rational::new(n.into(), d.into()).unwrap()));
    let power = |e| Expr::normal(system::Power, [x(), e]);
    assert_eq!(tex_of(&power(q(1, 3))), r"\sqrt[3]{x}");
    assert_eq!(tex_of(&power(q(-1, 2))), r"\frac{1}{\sqrt{x}}");
    assert_eq!(tex_of(&power(q(2, 3))), "x^{2/3}");
    let product = Expr::normal(system::Times, [x(), power(q(-2, 3))]);
    assert_eq!(tex_of(&product), "x x^{-2/3}");
    let product = Expr::normal(system::Times, [q(-2, 3), x()]);
    assert_eq!(tex_of(&product), r"-\frac{2 x}{3}");
    let minus = Expr::normal(system::Times, [Expr::number(Number::MINUS_ONE), q(-2, 3)]);
    assert_eq!(tex_of(&minus), r"-\left(-\frac{2}{3}\right)");
    assert_eq!(
        tex_of(&Expr::normal(system::Plus, [x(), q(-1, 3)])),
        r"x-\frac{1}{3}"
    );
}

#[test]
fn reals() {
    // Arbitrary-precision reals show their precision; machine reals all
    // their digits.
    assert_eq!(tex("1.5`5"), "1.5000");
    assert_eq!(tex("0.1`3"), "0.100");
    assert_eq!(tex("2.`20"), "2.0000000000000000000");
    assert_eq!(
        tex("1.5`30*^40"),
        r"1.50000000000000000000000000000\times 10^{40}"
    );
    assert_eq!(tex("-2.5`3*^-7"), r"-2.50\times 10^{-7}");
    assert_eq!(tex("1.*^6"), r"1.\times 10^6");
    assert_eq!(tex("0.`10"), "0.");
    assert_eq!(
        tex("12345678901234567890."),
        r"1.234567890123456789\times 10^{19}"
    );
}

#[test]
fn superscripts_as_bases_get_parentheses() {
    // Mathematica writes `{}^{\circ}^2` and `1.5\times 10^{20}^2`, which do
    // not typeset.
    assert_eq!(tex("°^2"), r"\left({}^{\circ}\right)^2");
    assert_eq!(tex("(1.5*^20)^2"), r"\left(1.5\times 10^{20}\right)^2");
    assert_eq!(tex("30 °"), r"30 {}^{\circ}");
}

#[test]
fn brackets_grow_around_tall_text_only() {
    assert_eq!(tex("f[g[x]]"), "f(g(x))");
    assert_eq!(tex("f[g[x^2]]"), r"f\left(g\left(x^2\right)\right)");
    assert_eq!(tex("f[g[x], x^2]"), r"f\left(g(x),x^2\right)");
    assert_eq!(tex("{f[a], {b}}"), r"\{f(a),\{b\}\}");
    assert_eq!(
        tex("{f[a], {Sqrt[b]}}"),
        r"\left\{f(a),\left\{\sqrt{b}\right\}\right\}"
    );
}

#[test]
fn deep_expressions_print() {
    // No recursion, and `\left` placed in one pass: far deeper than the
    // parser reads, in linear time.
    let depth = 100_000;
    let x = Expr::symbol(SymbolId::intern("Global`x").unwrap());
    let f = Expr::symbol(SymbolId::intern("Global`f").unwrap());
    let mut e = Expr::normal(system::Power, [x.clone(), Expr::number(Number::from(2))]);
    for _ in 0..depth {
        e = Expr::normal(f.clone(), [e]);
    }
    let printed = tex_of(&e);
    let left = r"f\left(";
    assert!(printed.starts_with(&left.repeat(3)));
    assert_eq!(
        printed.len(),
        depth * (left.len() + r"\right)".len()) + "x^2".len()
    );
    let mut e = x.clone();
    for _ in 0..depth {
        e = Expr::normal(system::Power, [x.clone(), e]);
    }
    assert_eq!(tex_of(&e).len(), depth * "x^{}".len() + 1 - 2);
    // `(\dots(x+x) x+x) x\dots`: a sum in each product gets parentheses.
    let mut e = x.clone();
    for i in 0..depth {
        let head = if i % 2 == 0 {
            system::Plus
        } else {
            system::Times
        };
        e = Expr::normal(head, [e, x.clone()]);
    }
    let printed = tex_of(&e);
    assert!(balanced(&printed));
    assert!(printed.ends_with("+x) x+x) x"));
}

// --- Random expressions ----------------------------------------------------------

fn leaf() -> impl Strategy<Value = Expr> {
    const NAMES: [&str; 13] = [
        "Global`x",
        "Global`y",
        "Global`xy",
        "Global`α",
        "Global`mu",
        "Global`a$1",
        "Global`f",
        "System`True",
        "System`Pi",
        "System`E",
        "System`I",
        "System`Degree",
        "TexTest`z",
    ];
    let symbol = proptest::sample::select(&NAMES[..])
        .prop_map(|s| Expr::symbol(SymbolId::intern(s).unwrap()));
    let number = proptest::sample::select(
        &[
            "0", "1", "2", "12", "-1", "-2", "1.5", "-1.5", "1.", "2.5`20", "-2.5`20", "1.*^-20",
            "1.5*^20", "1/2", "-1/2", "1/3", "-2/3",
        ][..],
    )
    .prop_map(|s| {
        let n: Number = match s.split_once('/') {
            Some((n, d)) => Rational::new(n.parse().unwrap(), d.parse().unwrap())
                .unwrap()
                .into(),
            None => s.parse().unwrap(),
        };
        Expr::number(n)
    });
    let string = proptest::sample::select(&["t", "a b", "_$%#&{}~^\\\"", "α\n", ""][..])
        .prop_map(Expr::string);
    prop_oneof![4 => symbol, 3 => number, 1 => string]
}

fn head() -> impl Strategy<Value = Expr> {
    const HEADS: [&str; 8] = [
        "System`Plus",
        "System`Times",
        "System`Power",
        "System`List",
        "System`Sqrt",
        "System`Hold",
        "Global`f",
        "Global`g",
    ];
    let named = proptest::sample::select(&HEADS[..])
        .prop_map(|s| Expr::symbol(SymbolId::intern(s).unwrap()));
    prop_oneof![5 => named, 1 => leaf()]
}

fn tree() -> impl Strategy<Value = Expr> {
    leaf().prop_recursive(5, 64, 4, |inner| {
        prop_oneof![
            5 => (head(), proptest::collection::vec(inner.clone(), 0..4))
                .prop_map(|(h, args)| Expr::normal(h, args)),
            1 => (inner.clone(), proptest::collection::vec(inner, 0..3))
                .prop_map(|(h, args)| Expr::normal(h, args)),
        ]
    })
}

/// Whether braces balance and every `\left` has its `\right`, in order.
fn balanced(text: &str) -> bool {
    let mut stack = Vec::new();
    for t in tokens(text) {
        match t.as_str() {
            "{" | "\\left" => stack.push(t),
            "}" if stack.pop().as_deref() != Some("{") => return false,
            "\\right" if stack.pop().as_deref() != Some("\\left") => return false,
            _ => {}
        }
    }
    stack.is_empty()
}

proptest! {
    #[test]
    fn text_is_balanced(e in tree()) {
        let printed = tex_of(&e);
        prop_assert!(balanced(&printed), "{}", printed);
    }
}

/// Every text in the tables and from random expressions typesets: with
/// `pdflatex` when it is ASCII, with `lualatex` otherwise (characters with
/// no LaTeX command are written as themselves). Needs a TeX installation:
/// `cargo test -p rtm-lang -- --ignored typesets`.
#[test]
#[ignore = "needs pdflatex and lualatex"]
fn typesets() {
    let mut texts: Vec<String> = MATHEMATICA
        .iter()
        .chain(DEVIATIONS)
        .map(|&(_, ours, _)| ours.to_owned())
        .collect();
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    // `PROPTEST_CASES` sets how many random expressions (default 2000).
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(2000);
    for _ in 0..cases {
        texts.push(tex_of(&tree().new_tree(&mut runner).unwrap().current()));
    }
    let (ascii, unicode): (Vec<_>, Vec<_>) = texts.into_iter().partition(|t| t.is_ascii());
    typeset("pdflatex", &ascii);
    typeset("lualatex", &unicode);
}

fn typeset(engine: &str, texts: &[String]) {
    let dir = std::env::temp_dir().join(format!("rtm-texform-{engine}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = String::from(
        "\\documentclass{article}\n\\usepackage{amsmath,amssymb}\n\\begin{document}\n",
    );
    for t in texts {
        writeln!(doc, "\\noindent ${t}$\\par").unwrap();
    }
    doc.push_str("\\end{document}\n");
    std::fs::write(dir.join("all.tex"), doc).unwrap();
    let status = std::process::Command::new(engine)
        .args(["-interaction=nonstopmode", "-halt-on-error", "all.tex"])
        .current_dir(&dir)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap_or_else(|e| panic!("{engine}: {e}"));
    let log = std::fs::read_to_string(dir.join("all.log")).unwrap_or_default();
    let errors: Vec<&str> = log
        .lines()
        .filter(|l| l.starts_with('!') || l.starts_with("l."))
        .collect();
    assert!(status.success(), "{engine}: {}", errors.join("\n"));
    std::fs::remove_dir_all(&dir).unwrap();
}
