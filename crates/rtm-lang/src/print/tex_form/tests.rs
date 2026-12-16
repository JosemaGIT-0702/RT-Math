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
    // Sums where Mathematica adds no thin space either (see DEVIATIONS).
    (r#"-1.5 + x"#, r#"-1.5+x"#, r#"-1.5+x"#),
    (r#"x + 1.5"#, r#"x+1.5"#, r#"x+1.5"#),
    (r#"1.5 x + y"#, r#"1.5 x+y"#, r#"1.5 x+y"#),
    (
        r#"2.5`20 + x"#,
        r#"2.5000000000000000000+x"#,
        r#"2.5000000000000000000+x"#,
    ),
    (
        r#"1.5*^20 + x"#,
        r#"1.5\times 10^{20}+x"#,
        r#"1.5\times 10^{20}+x"#,
    ),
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
    // A sum or product in the canonical order, as the evaluator leaves it,
    // prints in the user order (RFC 0007, "Display order"); Mathematica
    // prints an unevaluated one as it is. `Sqrt[2]` unevaluated is a call.
    (
        r#"Sqrt[2] x/2"#,
        r#"\frac{x \sqrt{2}}{2}"#,
        r#"\frac{\sqrt{2} x}{2}"#,
    ),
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
    // No thin space after a positive machine real followed by a sign in a
    // sum (checked 2026-12-14; Mathematica adds none after a negative,
    // arbitrary-precision or scientific real: `-1.5+x`, `1.5\times
    // 10^{20}+x`). Complex numbers likewise: `COMPLEX_DEVIATIONS`.
    (r#"1.5 + x"#, r#"1.5+x"#, r#"1.5\, +x"#),
    (r#"1.5 - x"#, r#"1.5-x"#, r#"1.5\, -x"#),
    (r#"1. + x"#, r#"1.+x"#, r#"1.\, +x"#),
    (r#"x + 1.5 + y"#, r#"x+1.5+y"#, r#"x+1.5\, +y"#),
    (r#"Plus[1.5, 2.5]"#, r#"1.5+2.5"#, r#"1.5\, +2.5"#),
    (r#"f[1.5 + x]"#, r#"f(1.5+x)"#, r#"f(1.5\, +x)"#),
    (r#"(1.5 + x) y"#, r#"(1.5+x) y"#, r#"(1.5\, +x) y"#),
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

/// Operators: inputs, our text and Mathematica's `TeXForm` of the same
/// unevaluated input, with `Rational[n, d]` read as a number (checked
/// 2026-12-11): the same TeX apart from spaces TeX ignores.
const OPERATORS: &[(&str, &str, &str)] = &[
    (r#"Rational[1, 3]"#, r#"\frac{1}{3}"#, r#"\frac{1}{3}"#),
    (r#"Rational[-2, 3]"#, r#"-\frac{2}{3}"#, r#"-\frac{2}{3}"#),
    (
        r#"f[Rational[1, 3]]"#,
        r#"f\left(\frac{1}{3}\right)"#,
        r#"f\left(\frac{1}{3}\right)"#,
    ),
    (
        r#"List[Rational[1, 3], Rational[-2, 3]]"#,
        r#"\left\{\frac{1}{3},-\frac{2}{3}\right\}"#,
        r#"\left\{\frac{1}{3},-\frac{2}{3}\right\}"#,
    ),
    (
        r#"List[Plus[a, b], Rule[c, d]]"#,
        r#"\{a+b,c\to d\}"#,
        r#"\{a+b,c\to d\}"#,
    ),
    (r#"Rule[a, b][x]"#, r#"(a\to b)(x)"#, r#"(a\to b)(x)"#),
    (
        r#"Map[f, x][y]"#,
        r#"(f\text{/@}x)(y)"#,
        r#"(f\text{/@}x)(y)"#,
    ),
    (
        r#"Composition[f, g][x]"#,
        r#"(f\text{@*}g)(x)"#,
        r#"(f\text{@*}g)(x)"#,
    ),
    (
        r#"Plus[a, Times[-1, Equal[b, c]]]"#,
        r#"a-(b=c)"#,
        r#"a-(b=c)"#,
    ),
    (
        r#"Plus[a, Times[-1, Rule[b, c]]]"#,
        r#"a-(b\to c)"#,
        r#"a-(b\to c)"#,
    ),
    (r#"Plus[a, Times[-1, Dot[b, c]]]"#, r#"a-b.c"#, r#"a-b.c"#),
    (
        r#"Plus[Rational[1, 3], a]"#,
        r#"\frac{1}{3}+a"#,
        r#"\frac{1}{3}+a"#,
    ),
    (
        r#"Plus[a, Rational[1, 3]]"#,
        r#"a+\frac{1}{3}"#,
        r#"a+\frac{1}{3}"#,
    ),
    (
        r#"Plus[a, Rational[-2, 3]]"#,
        r#"a-\frac{2}{3}"#,
        r#"a-\frac{2}{3}"#,
    ),
    (
        r#"Plus[a, Times[Rational[-2, 3], b]]"#,
        r#"a-\frac{2 b}{3}"#,
        r#"a-\frac{2 b}{3}"#,
    ),
    (
        r#"Plus[a, Times[Rational[-1, 3], b]]"#,
        r#"a-\frac{b}{3}"#,
        r#"a-\frac{b}{3}"#,
    ),
    (
        r#"Plus[a, Times[Rational[-2, 3], Power[x, -1]]]"#,
        r#"a-\frac{2}{3 x}"#,
        r#"a-\frac{2}{3 x}"#,
    ),
    (
        r#"Plus[a, Times[Rational[-1, 3], Power[x, -1]]]"#,
        r#"a-\frac{1}{3 x}"#,
        r#"a-\frac{1}{3 x}"#,
    ),
    (
        r#"Plus[Rational[1, 3], Times[-1, a]]"#,
        r#"\frac{1}{3}-a"#,
        r#"\frac{1}{3}-a"#,
    ),
    (r#"Plus[Equal[a, b], c]"#, r#"(a=b)+c"#, r#"(a=b)+c"#),
    (
        r#"Plus[Increment[a], b]"#,
        r#"a\text{++}+b"#,
        r#"a\text{++}+b"#,
    ),
    (
        r#"Plus[a, PreIncrement[b]]"#,
        r#"a+\text{++}b"#,
        r#"a+\text{++}b"#,
    ),
    (r#"Plus[Get["a"], b]"#, r#"<<\text{a}+b"#, r#"<<\text{a}+b"#),
    (
        r#"Times[-1, PreIncrement[a]]"#,
        r#"-\text{++}a"#,
        r#"-\text{++}a"#,
    ),
    (
        r#"Times[-1, Decrement[a]]"#,
        r#"-a\text{--}"#,
        r#"-a\text{--}"#,
    ),
    (
        r#"Plus[a, Times[-1, PreDecrement[b]]]"#,
        r#"a-\text{--}b"#,
        r#"a-\text{--}b"#,
    ),
    (
        r#"Times[-1, PreDecrement[a], b]"#,
        r#"-\text{--}a b"#,
        r#"-\text{--}a b"#,
    ),
    (
        r#"PreDecrement[Times[-1, a]]"#,
        r#"\text{--}(-a)"#,
        r#"\text{--}(-a)"#,
    ),
    (
        r#"Times[a, PreDecrement[b]]"#,
        r#"a (\text{--}b)"#,
        r#"a (\text{--}b)"#,
    ),
    (r#"Times[-1, Rule[a, b]]"#, r#"-(a\to b)"#, r#"-(a\to b)"#),
    (r#"Times[-1, Factorial[a]]"#, r#"-a!"#, r#"-a!"#),
    (r#"Times[-1, Dot[a, b]]"#, r#"-a.b"#, r#"-a.b"#),
    (r#"Times[-1, Equal[a, b]]"#, r#"-(a=b)"#, r#"-(a=b)"#),
    (
        r#"Times[-1, Power[x, Rational[1, 2]]]"#,
        r#"-\sqrt{x}"#,
        r#"-\sqrt{x}"#,
    ),
    (
        r#"Times[-1, Rational[1, 3]]"#,
        r#"-\frac{1}{3}"#,
        r#"-\frac{1}{3}"#,
    ),
    (r#"Times[Factorial[a], b]"#, r#"a! b"#, r#"a! b"#),
    (r#"Times[Dot[a, b], c]"#, r#"a.b c"#, r#"a.b c"#),
    (r#"Times[a, Dot[b, c]]"#, r#"a b.c"#, r#"a b.c"#),
    (
        r#"Times[Decrement[a], b]"#,
        r#"a\text{--} b"#,
        r#"a\text{--} b"#,
    ),
    (
        r#"Times[Get["a"], b]"#,
        r#"<<\text{a} b"#,
        r#"<<\text{a} b"#,
    ),
    (
        r#"Times[a, Power[x, Rational[-1, 2]]]"#,
        r#"\frac{a}{\sqrt{x}}"#,
        r#"\frac{a}{\sqrt{x}}"#,
    ),
    (
        r#"Times[a, Power[x, Rational[-1, 3]]]"#,
        r#"\frac{a}{\sqrt[3]{x}}"#,
        r#"\frac{a}{\sqrt[3]{x}}"#,
    ),
    (
        r#"Times[2, Power[x, Rational[1, 2]]]"#,
        r#"2 \sqrt{x}"#,
        r#"2 \sqrt{x}"#,
    ),
    (
        r#"Times[2, Power[x, Rational[1, 3]]]"#,
        r#"2 \sqrt[3]{x}"#,
        r#"2 \sqrt[3]{x}"#,
    ),
    (
        r#"Times[Rational[1, 3], a]"#,
        r#"\frac{a}{3}"#,
        r#"\frac{a}{3}"#,
    ),
    (
        r#"Times[Rational[2, 3], a]"#,
        r#"\frac{2 a}{3}"#,
        r#"\frac{2 a}{3}"#,
    ),
    (
        r#"Times[Rational[-2, 3], a]"#,
        r#"-\frac{2 a}{3}"#,
        r#"-\frac{2 a}{3}"#,
    ),
    (
        r#"Times[Rational[-3, 2], a]"#,
        r#"-\frac{3 a}{2}"#,
        r#"-\frac{3 a}{2}"#,
    ),
    (
        r#"Times[a, Rational[2, 3]]"#,
        r#"\frac{a 2}{3}"#,
        r#"\frac{a 2}{3}"#,
    ),
    (
        r#"Times[Rational[-2, 3], a, b]"#,
        r#"-\frac{2 a b}{3}"#,
        r#"-\frac{2 a b}{3}"#,
    ),
    (
        r#"Times[Rational[1, 3], a, b]"#,
        r#"\frac{a b}{3}"#,
        r#"\frac{a b}{3}"#,
    ),
    (
        r#"Times[Rational[1, 3], Plus[a, b]]"#,
        r#"\frac{a+b}{3}"#,
        r#"\frac{a+b}{3}"#,
    ),
    (
        r#"Times[Rational[2, 3], Power[x, -1]]"#,
        r#"\frac{2}{3 x}"#,
        r#"\frac{2}{3 x}"#,
    ),
    (
        r#"Times[Rational[1, 3], Power[x, -1]]"#,
        r#"\frac{1}{3 x}"#,
        r#"\frac{1}{3 x}"#,
    ),
    (
        r#"Times[Rational[-2, 3], Power[x, -1]]"#,
        r#"-\frac{2}{3 x}"#,
        r#"-\frac{2}{3 x}"#,
    ),
    (
        r#"Times[Rational[-2, 3], a, Power[x, -1]]"#,
        r#"-\frac{2 a}{3 x}"#,
        r#"-\frac{2 a}{3 x}"#,
    ),
    (
        r#"Times[Power[x, -1], Rational[-1, 3]]"#,
        r#"-\frac{1}{x 3}"#,
        r#"-\frac{1}{x 3}"#,
    ),
    (
        r#"Times[2, Rational[1, 3]]"#,
        r#"\frac{2}{3}"#,
        r#"\frac{2}{3}"#,
    ),
    (
        r#"Times[Rational[-1, 3], a]"#,
        r#"-\frac{a}{3}"#,
        r#"-\frac{a}{3}"#,
    ),
    (
        r#"Times[Rational[-1, 2], a]"#,
        r#"-\frac{a}{2}"#,
        r#"-\frac{a}{2}"#,
    ),
    (
        r#"Times[Rational[-1, 3], a, b]"#,
        r#"-\frac{a b}{3}"#,
        r#"-\frac{a b}{3}"#,
    ),
    (
        r#"Times[Rational[-1, 3], Power[x, -1]]"#,
        r#"-\frac{1}{3 x}"#,
        r#"-\frac{1}{3 x}"#,
    ),
    (
        r#"Times[Rational[-1, 3], a, Power[x, -1]]"#,
        r#"-\frac{a}{3 x}"#,
        r#"-\frac{a}{3 x}"#,
    ),
    (
        r#"Times[Rational[-1, 3], Power[a, 2]]"#,
        r#"-\frac{a^2}{3}"#,
        r#"-\frac{a^2}{3}"#,
    ),
    (
        r#"Times[Rational[-1, 3], f[x]]"#,
        r#"-\frac{f(x)}{3}"#,
        r#"-\frac{f(x)}{3}"#,
    ),
    (r#"Power[x, Rational[1, 2]]"#, r#"\sqrt{x}"#, r#"\sqrt{x}"#),
    (
        r#"Power[x, Rational[-1, 2]]"#,
        r#"\frac{1}{\sqrt{x}}"#,
        r#"\frac{1}{\sqrt{x}}"#,
    ),
    (
        r#"Power[x, Rational[1, 3]]"#,
        r#"\sqrt[3]{x}"#,
        r#"\sqrt[3]{x}"#,
    ),
    (
        r#"Power[x, Rational[-1, 3]]"#,
        r#"\frac{1}{\sqrt[3]{x}}"#,
        r#"\frac{1}{\sqrt[3]{x}}"#,
    ),
    (
        r#"Power[a, Rational[-1, 3]]"#,
        r#"\frac{1}{\sqrt[3]{a}}"#,
        r#"\frac{1}{\sqrt[3]{a}}"#,
    ),
    (
        r#"Power[Rational[1, 3], x]"#,
        r#"\left(\frac{1}{3}\right)^x"#,
        r#"\left(\frac{1}{3}\right)^x"#,
    ),
    (
        r#"Power[Rational[-2, 3], x]"#,
        r#"\left(-\frac{2}{3}\right)^x"#,
        r#"\left(-\frac{2}{3}\right)^x"#,
    ),
    (
        r#"Power[Power[x, Rational[1, 2]], 2]"#,
        r#"\sqrt{x}^2"#,
        r#"\sqrt{x}^2"#,
    ),
    (r#"Power[Part[a, 1], 2]"#, r#"a[[1]]^2"#, r#"a[[1]]^2"#),
    (r#"Power[Factorial[a], 2]"#, r#"(a!)^2"#, r#"(a!)^2"#),
    (r#"Equal[a, b]"#, r#"a=b"#, r#"a=b"#),
    (r#"Equal[a, b, c]"#, r#"a=b=c"#, r#"a=b=c"#),
    (r#"Unequal[a, b]"#, r#"a\neq b"#, r#"a\neq b"#),
    (r#"Less[a, b, c]"#, r#"a<b<c"#, r#"a<b<c"#),
    (r#"Equal[a, -1]"#, r#"a=-1"#, r#"a=-1"#),
    (r#"Equal[a, Times[-1, b]]"#, r#"a=-b"#, r#"a=-b"#),
    (r#"Equal[Plus[a, b], c]"#, r#"a+b=c"#, r#"a+b=c"#),
    (r#"Equal[Equal[a, b], c]"#, r#"(a=b)=c"#, r#"(a=b)=c"#),
    (r#"Equal[a, Equal[b, c]]"#, r#"a=(b=c)"#, r#"a=(b=c)"#),
    (r#"Less[Less[a, b], c]"#, r#"(a<b)<c"#, r#"(a<b)<c"#),
    (r#"Equal[a, Less[b, c]]"#, r#"a=(b<c)"#, r#"a=(b<c)"#),
    (r#"Equal[Less[a, b], c]"#, r#"(a<b)=c"#, r#"(a<b)=c"#),
    (
        r#"Inequality[a, Less, b, LessEqual, c]"#,
        r#"a<b\leq c"#,
        r#"a<b\leq c"#,
    ),
    (r#"SameQ[a, b]"#, r#"a\text{===}b"#, r#"a\text{===}b"#),
    (
        r#"UnsameQ[a, b, c]"#,
        r#"a\text{=!=}b\text{=!=}c"#,
        r#"a\text{=!=}b\text{=!=}c"#,
    ),
    (
        r#"SameQ[a, Equal[b, c]]"#,
        r#"a\text{===}(b=c)"#,
        r#"a\text{===}(b=c)"#,
    ),
    (
        r#"Equal[a, SameQ[b, c]]"#,
        r#"a=(b\text{===}c)"#,
        r#"a=(b\text{===}c)"#,
    ),
    (
        r#"SameQ[Equal[a, b], c]"#,
        r#"(a=b)\text{===}c"#,
        r#"(a=b)\text{===}c"#,
    ),
    (
        r#"SameQ[SameQ[a, b], c]"#,
        r#"(a\text{===}b)\text{===}c"#,
        r#"(a\text{===}b)\text{===}c"#,
    ),
    (
        r#"UnsameQ[a, SameQ[b, c]]"#,
        r#"a\text{=!=}(b\text{===}c)"#,
        r#"a\text{=!=}(b\text{===}c)"#,
    ),
    (r#"And[a, b]"#, r#"a\land b"#, r#"a\land b"#),
    (
        r#"Or[a, And[b, c]]"#,
        r#"a\lor(b\land c)"#,
        r#"a\lor (b\land c)"#,
    ),
    (
        r#"And[a, Or[b, c]]"#,
        r#"a\land(b\lor c)"#,
        r#"a\land (b\lor c)"#,
    ),
    (
        r#"Or[And[a, b], c]"#,
        r#"(a\land b)\lor c"#,
        r#"(a\land b)\lor c"#,
    ),
    (
        r#"And[Or[a, b], c]"#,
        r#"(a\lor b)\land c"#,
        r#"(a\lor b)\land c"#,
    ),
    (r#"Element[a, b]"#, r#"a\in b"#, r#"a\in b"#),
    (r#"Element[a, b, c]"#, r#"a\in b\in c"#, r#"a\in b\in c"#),
    (r#"Element[a, Equal[b, c]]"#, r#"a\in b=c"#, r#"a\in b=c"#),
    (r#"Dot[a, b]"#, r#"a.b"#, r#"a.b"#),
    (r#"Dot[a, Times[-1, b]]"#, r#"a.(-b)"#, r#"a.(-b)"#),
    (r#"Dot[a, -1]"#, r#"a.(-1)"#, r#"a.(-1)"#),
    (r#"Dot[a, Plus[b, c]]"#, r#"a.(b+c)"#, r#"a.(b+c)"#),
    (r#"Dot[Blank[], b]"#, r#"(\_).b"#, r#"(\_).b"#),
    (
        r#"NonCommutativeMultiply[a, b]"#,
        r#"a\text{**}b"#,
        r#"a\text{**}b"#,
    ),
    (r#"StringJoin[a, b]"#, r#"a<>b"#, r#"a<>b"#),
    (
        r#"StringJoin["a", "b"]"#,
        r#"\text{a}<>\text{b}"#,
        r#"\text{a}<>\text{b}"#,
    ),
    (r#"Factorial[a]"#, r#"a!"#, r#"a!"#),
    (r#"Factorial2[a]"#, r#"a\text{!!}"#, r#"a\text{!!}"#),
    (r#"Factorial[Factorial[a]]"#, r#"(a!)!"#, r#"(a!)!"#),
    (r#"Factorial[Times[-1, a]]"#, r#"(-a)!"#, r#"(-a)!"#),
    (r#"Factorial[-1]"#, r#"(-1)!"#, r#"(-1)!"#),
    (r#"Factorial[Plus[a, b]]"#, r#"(a+b)!"#, r#"(a+b)!"#),
    (r#"Factorial[f[x]]"#, r#"f(x)!"#, r#"f(x)!"#),
    (r#"Factorial[Power[x, 2]]"#, r#"x^2!"#, r#"x^2!"#),
    (r#"Derivative[1][f]"#, r#"f'"#, r#"f'"#),
    (r#"Derivative[2][f][x]"#, r#"f''(x)"#, r#"f''(x)"#),
    (r#"Derivative[1, 0][f]"#, r#"f^{(1,0)}"#, r#"f^{(1,0)}"#),
    (
        r#"Derivative[1][Derivative[1][f]]"#,
        r#"\left(f'\right)'"#,
        r#"\left(f'\right)'"#,
    ),
    (r#"Increment[a]"#, r#"a\text{++}"#, r#"a\text{++}"#),
    (r#"PreIncrement[a]"#, r#"\text{++}a"#, r#"\text{++}a"#),
    (r#"Decrement[a]"#, r#"a\text{--}"#, r#"a\text{--}"#),
    (r#"PreDecrement[a]"#, r#"\text{--}a"#, r#"\text{--}a"#),
    (
        r#"Increment[Increment[a]]"#,
        r#"a\text{++}\text{++}"#,
        r#"a\text{++}\text{++}"#,
    ),
    (
        r#"PreIncrement[Increment[a]]"#,
        r#"\text{++}(a\text{++})"#,
        r#"\text{++}(a\text{++})"#,
    ),
    (
        r#"Increment[PreIncrement[a]]"#,
        r#"\text{++}a\text{++}"#,
        r#"\text{++}a\text{++}"#,
    ),
    (
        r#"Increment[Times[-1, a]]"#,
        r#"(-a)\text{++}"#,
        r#"(-a)\text{++}"#,
    ),
    (
        r#"Increment[Plus[a, b]]"#,
        r#"(a+b)\text{++}"#,
        r#"(a+b)\text{++}"#,
    ),
    (r#"Part[a, 1]"#, r#"a[[1]]"#, r#"a[[1]]"#),
    (r#"Part[a, 1, 2]"#, r#"a[[1,2]]"#, r#"a[[1,2]]"#),
    (r#"Part[Plus[a, b], 1]"#, r#"(a+b)[[1]]"#, r#"(a+b)[[1]]"#),
    (r#"Part[f[x], 1]"#, r#"f(x)[[1]]"#, r#"f(x)[[1]]"#),
    (r#"Part[Part[a, 1], 2]"#, r#"a[[1]][[2]]"#, r#"a[[1]][[2]]"#),
    (
        r#"Part[a, Span[1, 2]]"#,
        r#"a[[1\text{;;}2]]"#,
        r#"a[[1\text{;;}2]]"#,
    ),
    (r#"Part[Times[-1, a], 1]"#, r#"(-a)[[1]]"#, r#"(-a)[[1]]"#),
    (r#"Part[a, 1][x]"#, r#"a[[1]][x]"#, r#"a[[1]][x]"#),
    (r#"Part[a, -1]"#, r#"a[[-1]]"#, r#"a[[-1]]"#),
    (r#"Span[a, b]"#, r#"a\text{;;}b"#, r#"a\text{;;}b"#),
    (r#"Span[1, b]"#, r#"1\text{;;}b"#, r#"1\text{;;}b"#),
    (
        r#"Span[a, b, c]"#,
        r#"a\text{;;}b\text{;;}c"#,
        r#"a\text{;;}b\text{;;}c"#,
    ),
    (r#"Span[-1, -2]"#, r#"-1\text{;;}-2"#, r#"-1\text{;;}-2"#),
    (
        r#"Span[Times[-1, a], b]"#,
        r#"-a\text{;;}b"#,
        r#"-a\text{;;}b"#,
    ),
    (r#"Rule[a, b]"#, r#"a\to b"#, r#"a\to b"#),
    (r#"Rule[a, Rule[b, c]]"#, r#"a\to b\to c"#, r#"a\to b\to c"#),
    (
        r#"Rule[Rule[a, b], c]"#,
        r#"(a\to b)\to c"#,
        r#"(a\to b)\to c"#,
    ),
    (r#"RuleDelayed[a, b]"#, r#"a:\to b"#, r#"a:\to b"#),
    (r#"Rule[a, -1]"#, r#"a\to-1"#, r#"a\to -1"#),
    (
        r#"ReplaceAll[a, Rule[b, c]]"#,
        r#"a\text{/.}\,b\to c"#,
        r#"a\text{/.}\, b\to c"#,
    ),
    (
        r#"ReplaceAll[ReplaceAll[a, b], c]"#,
        r#"a\text{/.}\,b\text{/.}\,c"#,
        r#"a\text{/.}\, b\text{/.}\, c"#,
    ),
    (
        r#"ReplaceAll[a, ReplaceAll[b, c]]"#,
        r#"a\text{/.}\,(b\text{/.}\,c)"#,
        r#"a\text{/.}\, (b\text{/.}\, c)"#,
    ),
    (
        r#"ReplaceRepeated[a, b]"#,
        r#"a\text{//.}\,b"#,
        r#"a\text{//.}\, b"#,
    ),
    (r#"Set[a, b]"#, r#"a=b"#, r#"a=b"#),
    (r#"Set[a, Set[b, c]]"#, r#"a=b=c"#, r#"a=b=c"#),
    (r#"Set[Set[a, b], c]"#, r#"(a=b)=c"#, r#"(a=b)=c"#),
    (
        r#"SetDelayed[f[Pattern[x, Blank[]]], Power[x, 2]]"#,
        r#"f(\text{x$\_$})\text{:=}x^2"#,
        r#"f(\text{x$\_$})\text{:=}x^2"#,
    ),
    (
        r#"UpSet[a, b]"#,
        r#"a\text{${}^{\wedge}$=}b"#,
        r#"a\text{${}^{\wedge}$=}b"#,
    ),
    (
        r#"UpSetDelayed[a, b]"#,
        r#"a\text{${}^{\wedge}$:=}b"#,
        r#"a\text{${}^{\wedge}$:=}b"#,
    ),
    (
        r#"TagSet[f, g[f], b]"#,
        r#"f\text{/:}g(f)=b"#,
        r#"f\text{/:}g(f)=b"#,
    ),
    (
        r#"TagSetDelayed[f, g[f], b]"#,
        r#"f\text{/:}g(f)\text{:=}b"#,
        r#"f\text{/:}g(f)\text{:=}b"#,
    ),
    (
        r#"TagSet[Set[a, b], c, d]"#,
        r#"(a=b)\text{/:}c=d"#,
        r#"(a=b)\text{/:}c=d"#,
    ),
    (
        r#"TagSet[f, Set[a, b], d]"#,
        r#"f\text{/:}(a=b)=d"#,
        r#"f\text{/:}(a=b)=d"#,
    ),
    (
        r#"TagSet[f, g, Set[a, b]]"#,
        r#"f\text{/:}g=(a=b)"#,
        r#"f\text{/:}g=(a=b)"#,
    ),
    (
        r#"TagSet[TagSet[f, g, h], c, d]"#,
        r#"(f\text{/:}g=h)\text{/:}c=d"#,
        r#"(f\text{/:}g=h)\text{/:}c=d"#,
    ),
    (
        r#"TagUnset[f, g[f]]"#,
        r#"f\text{/:}g(f)\text{=.}"#,
        r#"f\text{/:}g(f)\text{=.}"#,
    ),
    (r#"AddTo[a, b]"#, r#"a\text{+=}b"#, r#"a\text{+=}b"#),
    (r#"SubtractFrom[a, b]"#, r#"a\text{-=}b"#, r#"a\text{-=}b"#),
    (r#"TimesBy[a, b]"#, r#"a\text{*=}b"#, r#"a\text{*=}b"#),
    (r#"DivideBy[a, b]"#, r#"a\text{/=}b"#, r#"a\text{/=}b"#),
    (r#"ApplyTo[a, f]"#, r#"a\text{//=}f"#, r#"a\text{//=}f"#),
    (r#"Set[a, Rule[b, c]]"#, r#"a=b\to c"#, r#"a=b\to c"#),
    (r#"Rule[a, Set[b, c]]"#, r#"a\to(b=c)"#, r#"a\to (b=c)"#),
    (
        r#"AddTo[a, Rule[b, c]]"#,
        r#"a\text{+=}b\to c"#,
        r#"a\text{+=}b\to c"#,
    ),
    (
        r#"Rule[a, AddTo[b, c]]"#,
        r#"a\to(b\text{+=}c)"#,
        r#"a\to (b\text{+=}c)"#,
    ),
    (
        r#"ReplaceAll[a, AddTo[b, c]]"#,
        r#"a\text{/.}\,(b\text{+=}c)"#,
        r#"a\text{/.}\, (b\text{+=}c)"#,
    ),
    (
        r#"Set[a, Condition[b, c]]"#,
        r#"a=b\text{/;}c"#,
        r#"a=b\text{/;}c"#,
    ),
    (
        r#"SetDelayed[a, CompoundExpression[b, c]]"#,
        r#"a\text{:=}(b;c)"#,
        r#"a\text{:=}(b;c)"#,
    ),
    (r#"Get["a.m"]"#, r#"<<\text{a.m}"#, r#"<<\text{a.m}"#),
    (r#"Put[a, "b.m"]"#, r#"a>>\text{b.m}"#, r#"a>>\text{b.m}"#),
    (
        r#"PutAppend[a, "b.m"]"#,
        r#"a>>>\text{b.m}"#,
        r#"a>>>\text{b.m}"#,
    ),
    (r#"Slot[1]"#, r#"\text{$\#$1}"#, r#"\text{$\#$1}"#),
    (r#"Slot[2]"#, r#"\text{$\#$2}"#, r#"\text{$\#$2}"#),
    (r#"Slot[0]"#, r#"\text{$\#$0}"#, r#"\text{$\#$0}"#),
    (r#"Slot["a"]"#, r#"\text{$\#$a}"#, r#"\text{$\#$a}"#),
    (
        r#"SlotSequence[1]"#,
        r#"\text{$\#\#$1}"#,
        r#"\text{$\#\#$1}"#,
    ),
    (
        r#"SlotSequence[2]"#,
        r#"\text{$\#\#$2}"#,
        r#"\text{$\#\#$2}"#,
    ),
    (
        r#"SlotSequence[0]"#,
        r#"\text{$\#\#$0}"#,
        r#"\text{$\#\#$0}"#,
    ),
    (r#"Out[]"#, r#"\%"#, r#"\%"#),
    (r#"Out[-1]"#, r#"\%"#, r#"\%"#),
    (r#"Out[-2]"#, r#"\%\%"#, r#"\%\%"#),
    (r#"Out[-3]"#, r#"\%\%\%"#, r#"\%\%\%"#),
    (r#"Out[3]"#, r#"\text{$\%$3}"#, r#"\text{$\%$3}"#),
    (r#"CompoundExpression[a, b]"#, r#"a;b"#, r#"a;b"#),
    (
        r#"CompoundExpression[Set[a, b], c]"#,
        r#"a=b;c"#,
        r#"a=b;c"#,
    ),
    (
        r#"CompoundExpression[a, CompoundExpression[b, c]]"#,
        r#"a;(b;c)"#,
        r#"a;(b;c)"#,
    ),
    (
        r#"CompoundExpression[CompoundExpression[a, b], c]"#,
        r#"(a;b);c"#,
        r#"(a;b);c"#,
    ),
    (r#"f[CompoundExpression[a, b]]"#, r#"f(a;b)"#, r#"f(a;b)"#),
    (
        r#"Set[a, CompoundExpression[b, c]]"#,
        r#"a=(b;c)"#,
        r#"a=(b;c)"#,
    ),
    (
        r#"Plus[CompoundExpression[a, b], c]"#,
        r#"(a;b)+c"#,
        r#"(a;b)+c"#,
    ),
    (
        r#"MessageName[f, "usage"]"#,
        r#"f\text{::}\text{usage}"#,
        r#"f\text{::}\text{usage}"#,
    ),
    (
        r#"MessageName[f, "tag", "en"]"#,
        r#"f\text{::}\text{tag}\text{::}\text{en}"#,
        r#"f\text{::}\text{tag}\text{::}\text{en}"#,
    ),
    (
        r#"MessageName[f, "a1"]"#,
        r#"f\text{::}\text{a1}"#,
        r#"f\text{::}\text{a1}"#,
    ),
    (
        r#"MessageName[f, "a b"]"#,
        r#"f\text{::}\text{a b}"#,
        r#"f\text{::}\text{a b}"#,
    ),
    (
        r#"MessageName[f, "1a"]"#,
        r#"f\text{::}\text{1a}"#,
        r#"f\text{::}\text{1a}"#,
    ),
    (
        r#"MessageName[f, "a`b"]"#,
        r#"f\text{::}\text{a$\grave{}$b}"#,
        r#"f\text{::}\text{a$\grave{ }$b}"#,
    ),
    (
        r#"MessageName[f, ""]"#,
        r#"f\text{::}\text{}"#,
        r#"f\text{::}\text{}"#,
    ),
    (r#"Map[f, x]"#, r#"f\text{/@}x"#, r#"f\text{/@}x"#),
    (
        r#"Map[f, Map[g, x]]"#,
        r#"f\text{/@}g\text{/@}x"#,
        r#"f\text{/@}g\text{/@}x"#,
    ),
    (
        r#"Map[Map[f, g], x]"#,
        r#"(f\text{/@}g)\text{/@}x"#,
        r#"(f\text{/@}g)\text{/@}x"#,
    ),
    (r#"Map[f, -1]"#, r#"f\text{/@}(-1)"#, r#"f\text{/@}(-1)"#),
    (
        r#"Map[f, Times[-1, a]]"#,
        r#"f\text{/@}(-a)"#,
        r#"f\text{/@}(-a)"#,
    ),
    (
        r#"Map[Times[-1, a], f]"#,
        r#"(-a)\text{/@}f"#,
        r#"(-a)\text{/@}f"#,
    ),
    (r#"MapAll[f, x]"#, r#"f\text{//@}x"#, r#"f\text{//@}x"#),
    (r#"Apply[f, x]"#, r#"f\text{@@}x"#, r#"f\text{@@}x"#),
    (
        r#"Apply[f, Times[-1, a]]"#,
        r#"f\text{@@}(-a)"#,
        r#"f\text{@@}(-a)"#,
    ),
    (r#"MapApply[f, x]"#, r#"f\text{@@@}x"#, r#"f\text{@@@}x"#),
    (r#"Composition[f, g]"#, r#"f\text{@*}g"#, r#"f\text{@*}g"#),
    (
        r#"Composition[f, g, h]"#,
        r#"f\text{@*}g\text{@*}h"#,
        r#"f\text{@*}g\text{@*}h"#,
    ),
    (
        r#"Composition[f, Times[-1, a]]"#,
        r#"f\text{@*}(-a)"#,
        r#"f\text{@*}(-a)"#,
    ),
    (
        r#"Composition[Times[-1, a], f]"#,
        r#"(-a)\text{@*}f"#,
        r#"(-a)\text{@*}f"#,
    ),
    (
        r#"RightComposition[f, g]"#,
        r#"f\text{/*}g"#,
        r#"f\text{/*}g"#,
    ),
    (
        r#"Pattern[x, Blank[]]"#,
        r#"\text{x$\_$}"#,
        r#"\text{x$\_$}"#,
    ),
    (
        r#"Pattern[x, Blank[h]]"#,
        r#"\text{x$\_$h}"#,
        r#"\text{x$\_$h}"#,
    ),
    (
        r#"Pattern[x, BlankSequence[]]"#,
        r#"\text{x$\_\_$}"#,
        r#"\text{x$\_\_$}"#,
    ),
    (r#"Blank[]"#, r#"\_"#, r#"\_"#),
    (r#"Blank[h]"#, r#"\text{$\_$h}"#, r#"\text{$\_$h}"#),
    (r#"BlankSequence[]"#, r#"\_\_"#, r#"\_\_"#),
    (
        r#"BlankNullSequence[h]"#,
        r#"\text{$\_\_\_$h}"#,
        r#"\text{$\_\_\_$h}"#,
    ),
    (r#"Pattern[x, Alternatives[a, b]]"#, r#"x:a|b"#, r#"x:a|b"#),
    (r#"Pattern[x, f[y]]"#, r#"x:f(y)"#, r#"x:f(y)"#),
    (r#"Pattern[x, Plus[a, b]]"#, r#"x:a+b"#, r#"x:a+b"#),
    (r#"Pattern[x, Times[a, b]]"#, r#"x:a b"#, r#"x:a b"#),
    (r#"Pattern[x, Power[a, b]]"#, r#"x:a^b"#, r#"x:a^b"#),
    (
        r#"Pattern[x, Rule[a, b]]"#,
        r#"x:(a\to b)"#,
        r#"x:(a\to b)"#,
    ),
    (
        r#"Pattern[x, PatternTest[Blank[], f]]"#,
        r#"x:\_?f"#,
        r#"x:\_?f"#,
    ),
    (
        r#"Pattern[x, Pattern[y, Blank[]]]"#,
        r#"x:\text{y$\_$}"#,
        r#"x:\text{y$\_$}"#,
    ),
    (r#"Pattern[x, b][y]"#, r#"(x:b)(y)"#, r#"(x:b)(y)"#),
    (
        r#"Pattern[x, Blank[]][y]"#,
        r#"\text{x$\_$}(y)"#,
        r#"\text{x$\_$}(y)"#,
    ),
    (
        r#"Part[Pattern[x, Blank[]], 1]"#,
        r#"\text{x$\_$}[[1]]"#,
        r#"\text{x$\_$}[[1]]"#,
    ),
    (r#"Plus[a, Pattern[x, b]]"#, r#"a+(x:b)"#, r#"a+(x:b)"#),
    (
        r#"Plus[Pattern[x, Blank[]], Pattern[y, Blank[]]]"#,
        r#"\text{x$\_$}+\text{y$\_$}"#,
        r#"\text{x$\_$}+\text{y$\_$}"#,
    ),
    (
        r#"Times[Pattern[x, Blank[]], 2]"#,
        r#"\text{x$\_$} 2"#,
        r#"\text{x$\_$} 2"#,
    ),
    (
        r#"Times[2, Pattern[x, Blank[h]]]"#,
        r#"2 \text{x$\_$h}"#,
        r#"2 \text{x$\_$h}"#,
    ),
    (
        r#"Power[Pattern[x, Plus[a, b]], 2]"#,
        r#"(x:a+b)^2"#,
        r#"(x:a+b)^2"#,
    ),
    (
        r#"Rule[Pattern[x, Blank[]], x]"#,
        r#"\text{x$\_$}\to x"#,
        r#"\text{x$\_$}\to x"#,
    ),
    (r#"Times[2, Blank[]]"#, r#"2 \_"#, r#"2 \_"#),
    (
        r#"Times[2, Blank[h]]"#,
        r#"2 \text{$\_$h}"#,
        r#"2 \text{$\_$h}"#,
    ),
    (r#"Plus[BlankSequence[], 1]"#, r#"\_\_+1"#, r#"\_\_+1"#),
    (
        r#"Optional[Pattern[x, Blank[]]]"#,
        r#"\text{x$\_$.}"#,
        r#"\text{x$\_$.}"#,
    ),
    (r#"Optional[Blank[]]"#, r#"\text{$\_$.}"#, r#"\text{$\_$.}"#),
    (
        r#"Optional[Pattern[x, Blank[]], 0]"#,
        r#"\text{x$\_$}:0"#,
        r#"\text{x$\_$}:0"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[h]], 0]"#,
        r#"\text{x$\_$h}:0"#,
        r#"\text{x$\_$h}:0"#,
    ),
    (r#"Optional[Blank[], 0]"#, r#"\_:0"#, r#"\_:0"#),
    (
        r#"Optional[Pattern[x, Plus[a, b]], c]"#,
        r#"x:a+b:c"#,
        r#"x:a+b:c"#,
    ),
    (r#"Optional[Pattern[x, a], b]"#, r#"x:a:b"#, r#"x:a:b"#),
    (
        r#"Optional[Pattern[x, Blank[]], Plus[a, b]]"#,
        r#"\text{x$\_$}:a+b"#,
        r#"\text{x$\_$}:a+b"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[]], Rule[a, b]]"#,
        r#"\text{x$\_$}:(a\to b)"#,
        r#"\text{x$\_$}:(a\to b)"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[]], Optional[Pattern[y, Blank[]], 1]]"#,
        r#"\text{x$\_$}:\text{y$\_$}:1"#,
        r#"\text{x$\_$}:\text{y$\_$}:1"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[]], Pattern[y, Blank[]]]"#,
        r#"\text{x$\_$}:\text{y$\_$}"#,
        r#"\text{x$\_$}:\text{y$\_$}"#,
    ),
    (
        r#"Pattern[x, Optional[Pattern[y, Blank[]], 1]]"#,
        r#"x:(\text{y$\_$}:1)"#,
        r#"x:(\text{y$\_$}:1)"#,
    ),
    (
        r#"Pattern[x, Optional[Blank[]]]"#,
        r#"x:\text{$\_$.}"#,
        r#"x:\text{$\_$.}"#,
    ),
    (
        r#"Times[2, Optional[Pattern[x, Blank[]]]]"#,
        r#"2 \text{x$\_$.}"#,
        r#"2 \text{x$\_$.}"#,
    ),
    (
        r#"Times[2, Optional[Blank[]]]"#,
        r#"2 \text{$\_$.}"#,
        r#"2 \text{$\_$.}"#,
    ),
    (
        r#"Times[2, Optional[Pattern[x, Blank[]], 1]]"#,
        r#"2 (\text{x$\_$}:1)"#,
        r#"2 (\text{x$\_$}:1)"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[]]][y]"#,
        r#"\text{x$\_$.}(y)"#,
        r#"\text{x$\_$.}(y)"#,
    ),
    (
        r#"Rule[Optional[Pattern[x, Blank[]]], 1]"#,
        r#"\text{x$\_$.}\to1"#,
        r#"\text{x$\_$.}\to 1"#,
    ),
    (
        r#"PatternTest[Pattern[x, Blank[]], f]"#,
        r#"\text{x$\_$}?f"#,
        r#"\text{x$\_$}?f"#,
    ),
    (r#"PatternTest[x, f[y]]"#, r#"x?(f(y))"#, r#"x?(f(y))"#),
    (
        r#"PatternTest[PatternTest[x, f], g]"#,
        r#"(x?f)?g"#,
        r#"(x?f)?g"#,
    ),
    (
        r#"PatternTest[Pattern[x, Blank[]], f][y]"#,
        r#"\text{x$\_$}?f(y)"#,
        r#"\text{x$\_$}?f(y)"#,
    ),
    (
        r#"Times[2, PatternTest[Blank[], f]]"#,
        r#"2 \_?f"#,
        r#"2 \_?f"#,
    ),
    (
        r#"Times[2, PatternTest[Pattern[x, Blank[]], f]]"#,
        r#"2 \text{x$\_$}?f"#,
        r#"2 \text{x$\_$}?f"#,
    ),
    (
        r#"Condition[Pattern[x, Blank[]], Greater[x, 0]]"#,
        r#"\text{x$\_$}\text{/;}x>0"#,
        r#"\text{x$\_$}\text{/;}x>0"#,
    ),
    (
        r#"Condition[a, Condition[b, c]]"#,
        r#"a\text{/;}(b\text{/;}c)"#,
        r#"a\text{/;}(b\text{/;}c)"#,
    ),
    (
        r#"Condition[Condition[a, b], c]"#,
        r#"a\text{/;}b\text{/;}c"#,
        r#"a\text{/;}b\text{/;}c"#,
    ),
    (
        r#"Condition[Rule[a, b], c]"#,
        r#"(a\to b)\text{/;}c"#,
        r#"(a\to b)\text{/;}c"#,
    ),
    (
        r#"Rule[Condition[a, b], c]"#,
        r#"a\text{/;}b\to c"#,
        r#"a\text{/;}b\to c"#,
    ),
    (
        r#"RuleDelayed[Condition[f[Pattern[x, Blank[]]], Greater[x, 0]], x]"#,
        r#"f(\text{x$\_$})\text{/;}x>0:\to x"#,
        r#"f(\text{x$\_$})\text{/;}x>0:\to x"#,
    ),
    (r#"Repeated[a]"#, r#"a\text{..}"#, r#"a\text{..}"#),
    (r#"RepeatedNull[a]"#, r#"a\text{...}"#, r#"a\text{...}"#),
    (
        r#"Repeated[Repeated[a]]"#,
        r#"(a\text{..})\text{..}"#,
        r#"(a\text{..})\text{..}"#,
    ),
    (
        r#"Repeated[Plus[a, b]]"#,
        r#"a+b\text{..}"#,
        r#"a+b\text{..}"#,
    ),
    (
        r#"Repeated[Blank[]]"#,
        r#"(\_)\text{..}"#,
        r#"(\_)\text{..}"#,
    ),
    (
        r#"Repeated[BlankSequence[]]"#,
        r#"(\_\_)\text{..}"#,
        r#"(\_\_)\text{..}"#,
    ),
    (
        r#"Repeated[Blank[h]]"#,
        r#"\text{$\_$h}\text{..}"#,
        r#"\text{$\_$h}\text{..}"#,
    ),
    (r#"Repeated[1]"#, r#"(1)\text{..}"#, r#"(1)\text{..}"#),
    (
        r#"Repeated[Plus[a, 1]]"#,
        r#"a+1\text{..}"#,
        r#"a+1\text{..}"#,
    ),
    (
        r#"Repeated[Plus[a, 1.5]]"#,
        r#"a+1.5\text{..}"#,
        r#"a+1.5\text{..}"#,
    ),
    (r#"Repeated[f[1]]"#, r#"f(1)\text{..}"#, r#"f(1)\text{..}"#),
    (r#"RepeatedNull[1]"#, r#"(1)\text{...}"#, r#"(1)\text{...}"#),
    (r#"Alternatives[a, b, c]"#, r#"a|b|c"#, r#"a|b|c"#),
    (
        r#"Alternatives[Alternatives[a, b], c]"#,
        r#"(a|b)|c"#,
        r#"(a|b)|c"#,
    ),
    (
        r#"Alternatives[a, Rule[b, c]]"#,
        r#"a|(b\to c)"#,
        r#"a|(b\to c)"#,
    ),
    (
        r#"Rule[Alternatives[a, b], c]"#,
        r#"a|b\to c"#,
        r#"a|b\to c"#,
    ),
    (
        r#"StringExpression[a, b]"#,
        r#"a\sim\sim b"#,
        r#"a\sim \sim b"#,
    ),
    (
        r#"StringExpression["a", Blank[]]"#,
        r#"\text{a}\sim\sim\_"#,
        r#"\text{a}\sim \sim \_"#,
    ),
    (
        r#"StringExpression[a, Alternatives[b, c]]"#,
        r#"a\sim\sim b|c"#,
        r#"a\sim \sim b|c"#,
    ),
    (
        r#"Alternatives[a, StringExpression[b, c]]"#,
        r#"a|(b\sim\sim c)"#,
        r#"a|(b\sim \sim c)"#,
    ),
    (r#"Not[a]"#, r#"\neg a"#, r#"\neg a"#),
    (r#"Not[Not[a]]"#, r#"\neg(\neg a)"#, r#"\neg (\neg a)"#),
    (
        r#"Not[And[a, b]]"#,
        r#"\neg(a\land b)"#,
        r#"\neg (a\land b)"#,
    ),
    (r#"Not[Equal[a, b]]"#, r#"\neg a=b"#, r#"\neg a=b"#),
    (r#"Not[Plus[a, b]]"#, r#"\neg a+b"#, r#"\neg a+b"#),
    (r#"And[Not[a], b]"#, r#"\neg a\land b"#, r#"\neg a\land b"#),
    (r#"And[a, Not[b]]"#, r#"a\land\neg b"#, r#"a\land \neg b"#),
    (r#"Times[a, Not[b]]"#, r#"a (\neg b)"#, r#"a (\neg b)"#),
    (r#"Equal[a, Not[b]]"#, r#"a=(\neg b)"#, r#"a=(\neg b)"#),
    (r#"Plus[Not[a], b]"#, r#"(\neg a)+b"#, r#"(\neg a)+b"#),
    (r#"Rule[a, Not[b]]"#, r#"a\to\neg b"#, r#"a\to \neg b"#),
    (
        r#"Function[Plus[Slot[1], 1]]"#,
        r#"\text{$\#$1}+1\&"#,
        r#"\text{$\#$1}+1\&"#,
    ),
    (r#"Function[Function[a]]"#, r#"(a\&)\&"#, r#"(a\&)\&"#),
    (r#"f[Function[a]]"#, r#"f(a\&)"#, r#"f(a\&)"#),
    (r#"Function[a][x]"#, r#"(a\&)(x)"#, r#"(a\&)(x)"#),
    (r#"List[Function[b]]"#, r#"\{b\&\}"#, r#"\{b\&\}"#),
    (r#"Set[a, Function[b]]"#, r#"a=b\&"#, r#"a=b\&"#),
    (r#"Rule[a, Function[b]]"#, r#"a\to(b\&)"#, r#"a\to (b\&)"#),
    (r#"Function[Rule[a, b]]"#, r#"a\to b\&"#, r#"a\to b\&"#),
    (r#"Function[Set[a, b]]"#, r#"(a=b)\&"#, r#"(a=b)\&"#),
    (
        r#"Function[CompoundExpression[a, b]]"#,
        r#"(a;b)\&"#,
        r#"(a;b)\&"#,
    ),
    (
        r#"Times[Plus[a, b], Function[c]]"#,
        r#"(a+b) (c\&)"#,
        r#"(a+b) (c\&)"#,
    ),
    (
        r#"Condition[a, Function[b]]"#,
        r#"a\text{/;}(b\&)"#,
        r#"a\text{/;}(b\&)"#,
    ),
    (
        r#"Function[Condition[a, b]]"#,
        r#"a\text{/;}b\&"#,
        r#"a\text{/;}b\&"#,
    ),
    (
        r#"Composition[f, Function[a]]"#,
        r#"f\text{@*}(a\&)"#,
        r#"f\text{@*}(a\&)"#,
    ),
    (
        r#"Map[Function[a], x]"#,
        r#"(a\&)\text{/@}x"#,
        r#"(a\&)\text{/@}x"#,
    ),
    (
        r#"PatternTest[x, Function[Greater[Slot[1], 0]]]"#,
        r#"x?(\text{$\#$1}>0\&)"#,
        r#"x?(\text{$\#$1}>0\&)"#,
    ),
    (r#"Unset[a]"#, r#"a\text{=.}"#, r#"a\text{=.}"#),
    (
        r#"Unset[Plus[a, b]]"#,
        r#"(a+b)\text{=.}"#,
        r#"(a+b)\text{=.}"#,
    ),
    (r#"Plus[Unset[a], b]"#, r#"a\text{=.}+b"#, r#"a\text{=.}+b"#),
    (r#"CompoundExpression[a, Null]"#, r#"a;"#, r#"a;"#),
    (r#"CompoundExpression[a, b, Null]"#, r#"a;b;"#, r#"a;b;"#),
    (r#"Slot["a b"]"#, r#"\text{$\#$a b}"#, r#"\text{$\#$a b}"#),
    (r#"Slot["1a"]"#, r#"\text{$\#$1a}"#, r#"\text{$\#$1a}"#),
    (
        r#"Repeated[Dot[a, 1.]]"#,
        r#"a.1.\text{..}"#,
        r#"a.1.\text{..}"#,
    ),
    (
        r#"Times[-1, PreDecrement[a]]"#,
        r#"-\text{--}a"#,
        r#"-\text{--}a"#,
    ),
    (
        r#"RepeatedNull[Plus[a, 1.]]"#,
        r#"a+1.\text{...}"#,
        r#"a+1.\text{...}"#,
    ),
    (r#"Rule[Function[a], b]"#, r#"(a\&)\to b"#, r#"(a\&)\to b"#),
    (r#"Power[Function[a], 2]"#, r#"(a\&)^2"#, r#"(a\&)^2"#),
    (r#"Equal[Function[a], b]"#, r#"(a\&)=b"#, r#"(a\&)=b"#),
    (r#"Part[Function[a], 1]"#, r#"(a\&)[[1]]"#, r#"(a\&)[[1]]"#),
    (r#"Set[Function[a], b]"#, r#"a\&=b"#, r#"a\&=b"#),
    (
        r#"And[Function[a], b]"#,
        r#"(a\&)\land b"#,
        r#"(a\&)\land b"#,
    ),
    (
        r#"CompoundExpression[Function[a], b]"#,
        r#"a\&;b"#,
        r#"a\&;b"#,
    ),
    (r#"Not[Function[a]]"#, r#"\neg(a\&)"#, r#"\neg (a\&)"#),
    (
        r#"Times[Increment[a], b]"#,
        r#"a\text{++} b"#,
        r#"a\text{++} b"#,
    ),
    (r#"Times[Part[a, 1], b]"#, r#"a[[1]] b"#, r#"a[[1]] b"#),
    (
        r#"Inequality[a, Less, b, Equal, c, Greater, d]"#,
        r#"a<b=c>d"#,
        r#"a<b=c>d"#,
    ),
    (r#"Inequality[a, Unequal, b]"#, r#"a\neq b"#, r#"a\neq b"#),
    (
        r#"Equal[Plus[a, b], Times[c, d]]"#,
        r#"a+b=c d"#,
        r#"a+b=c d"#,
    ),
    (r#"Rule[a, Plus[b, c]]"#, r#"a\to b+c"#, r#"a\to b+c"#),
    (
        r#"List[Rule[a, 1], Rule[b, 2]]"#,
        r#"\{a\to1,b\to2\}"#,
        r#"\{a\to 1,b\to 2\}"#,
    ),
    (r#"f[Rule[a, b]]"#, r#"f(a\to b)"#, r#"f(a\to b)"#),
    (
        r#"Pattern[xy, Blank[]]"#,
        r#"\text{xy$\_$}"#,
        r#"\text{xy$\_$}"#,
    ),
    (
        r#"Power[Slot[1], 2]"#,
        r#"\text{$\#$1}^2"#,
        r#"\text{$\#$1}^2"#,
    ),
    (r#"Power[Out[], 2]"#, r#"\%^2"#, r#"\%^2"#),
    (
        r#"Plus[Out[3], 1]"#,
        r#"\text{$\%$3}+1"#,
        r#"\text{$\%$3}+1"#,
    ),
    (
        r#"Power[Derivative[1][f][x], 2]"#,
        r#"f'(x)^2"#,
        r#"f'(x)^2"#,
    ),
    (
        r#"Power[Derivative[1][f], 2]"#,
        r#"\left(f'\right)^2"#,
        r#"\left(f'\right)^2"#,
    ),
    (r#"Derivative[1][f][x, y]"#, r#"f'(x,y)"#, r#"f'(x,y)"#),
    (r#"Derivative[3][f]"#, r#"f^{(3)}"#, r#"f^{(3)}"#),
    (r#"Derivative[n][f]"#, r#"f^{(n)}"#, r#"f^{(n)}"#),
    (r#"Derivative[1][Plus[f, g]]"#, r#"(f+g)'"#, r#"(f+g)'"#),
    (
        r#"Derivative[1, 2][f][x, y]"#,
        r#"f^{(1,2)}(x,y)"#,
        r#"f^{(1,2)}(x,y)"#,
    ),
    (
        r#"List[Derivative[1][f]]"#,
        r#"\left\{f'\right\}"#,
        r#"\left\{f'\right\}"#,
    ),
    (r#"Dot[1., b]"#, r#"1..b"#, r#"1..b"#),
    (
        r#"Times[x, Power[y, Rational[-2, 3]]]"#,
        r#"\frac{x}{y^{2/3}}"#,
        r#"\frac{x}{y^{2/3}}"#,
    ),
    (
        r#"Times[a, Power[x, Rational[-1, 2]], Power[y, -1]]"#,
        r#"\frac{a}{\sqrt{x} y}"#,
        r#"\frac{a}{\sqrt{x} y}"#,
    ),
    (
        r#"Times[Power[x, Rational[-1, 2]], -1]"#,
        r#"-\frac{1}{\sqrt{x}}"#,
        r#"-\frac{1}{\sqrt{x}}"#,
    ),
];

/// Where the text of an operator differs from Mathematica's on purpose
/// (RFC 0002, `TeXForm`): input, our text, Mathematica's.
const OPERATOR_DEVIATIONS: &[(&str, &str, &str)] = &[
    // ``System` `` names are `\mathrm` and others `\mathit` (Mathematica: `\text`).
    (
        r#"Times[Span[a, b], Span[1, All]]"#,
        r#"(a\text{;;}b) (1\text{;;}\mathrm{All})"#,
        r#"(a\text{;;}b) (1\text{;;}\text{All})"#,
    ),
    (r#"Equal[a]"#, r#"\mathrm{Equal}[a]"#, r#"\text{Equal}[a]"#),
    (r#"Equal[]"#, r#"\mathrm{Equal}[]"#, r#"\text{Equal}[]"#),
    (r#"Not[a, b]"#, r#"\mathrm{Not}[a,b]"#, r#"\text{Not}[a,b]"#),
    (
        r#"Derivative[1]"#,
        r#"\mathrm{Derivative}[1]"#,
        r#"\text{Derivative}[1]"#,
    ),
    (r#"Part[a]"#, r#"\mathrm{Part}[a]"#, r#"\text{Part}[a]"#),
    (
        r#"Span[a, All]"#,
        r#"a\text{;;}\mathrm{All}"#,
        r#"a\text{;;}\text{All}"#,
    ),
    (
        r#"Span[1, All]"#,
        r#"1\text{;;}\mathrm{All}"#,
        r#"1\text{;;}\text{All}"#,
    ),
    (
        r#"Span[a, All, c]"#,
        r#"a\text{;;}\mathrm{All}\text{;;}c"#,
        r#"a\text{;;}\text{All}\text{;;}c"#,
    ),
    (
        r#"Span[1, All, c]"#,
        r#"1\text{;;}\mathrm{All}\text{;;}c"#,
        r#"1\text{;;}\text{All}\text{;;}c"#,
    ),
    (r#"Span[a]"#, r#"\mathrm{Span}[a]"#, r#"\text{Span}[a]"#),
    (
        r#"Rule[a, b, c]"#,
        r#"\mathrm{Rule}[a,b,c]"#,
        r#"\text{Rule}[a,b,c]"#,
    ),
    (r#"Get[a]"#, r#"\mathrm{Get}[a]"#, r#"\text{Get}[a]"#),
    (
        r#"Function[x, x, Listable]"#,
        r#"\mathrm{Function}[x,x,\mathrm{Listable}]"#,
        r#"\text{Function}[x,x,\text{Listable}]"#,
    ),
    (r#"Slot[a]"#, r#"\mathrm{Slot}[a]"#, r#"\text{Slot}[a]"#),
    (r#"Slot[-1]"#, r#"\mathrm{Slot}[-1]"#, r#"\text{Slot}[-1]"#),
    (
        r#"Slot[1.5]"#,
        r#"\mathrm{Slot}[1.5]"#,
        r#"\text{Slot}[1.5]"#,
    ),
    (
        r#"Slot[1, 2]"#,
        r#"\mathrm{Slot}[1,2]"#,
        r#"\text{Slot}[1,2]"#,
    ),
    (r#"Out[0]"#, r#"\mathrm{Out}[0]"#, r#"\text{Out}[0]"#),
    (r#"Out[a]"#, r#"\mathrm{Out}[a]"#, r#"\text{Out}[a]"#),
    (r#"Out[1, 2]"#, r#"\mathrm{Out}[1,2]"#, r#"\text{Out}[1,2]"#),
    (
        r#"CompoundExpression[Null, a]"#,
        r#"\mathrm{Null};a"#,
        r#"\text{Null};a"#,
    ),
    (
        r#"CompoundExpression[a, Null, b]"#,
        r#"a;\mathrm{Null};b"#,
        r#"a;\text{Null};b"#,
    ),
    (
        r#"CompoundExpression[a]"#,
        r#"\mathrm{CompoundExpression}[a]"#,
        r#"\text{CompoundExpression}[a]"#,
    ),
    (
        r#"CompoundExpression[]"#,
        r#"\mathrm{CompoundExpression}[]"#,
        r#"\text{CompoundExpression}[]"#,
    ),
    (
        r#"MessageName[f, x]"#,
        r#"\mathrm{MessageName}[f,x]"#,
        r#"\text{MessageName}[f,x]"#,
    ),
    (
        r#"MessageName[f]"#,
        r#"\mathrm{MessageName}[f]"#,
        r#"\text{MessageName}[f]"#,
    ),
    (
        r#"MessageName[f[x], "t"]"#,
        r#"\mathrm{MessageName}[f(x),\text{t}]"#,
        r#"\text{MessageName}[f(x),\text{t}]"#,
    ),
    (
        r#"MessageName[Plus[a, b], "t"]"#,
        r#"\mathrm{MessageName}[a+b,\text{t}]"#,
        r#"\text{MessageName}[a+b,\text{t}]"#,
    ),
    (
        r#"MessageName["s", "t"]"#,
        r#"\mathrm{MessageName}[\text{s},\text{t}]"#,
        r#"\text{MessageName}[\text{s},\text{t}]"#,
    ),
    (
        r#"MessageName[f, "t", "u", "v"]"#,
        r#"\mathrm{MessageName}[f,\text{t},\text{u},\text{v}]"#,
        r#"\text{MessageName}[f,\text{t},\text{u},\text{v}]"#,
    ),
    (
        r#"Map[f, x, List[2]]"#,
        r#"\mathrm{Map}[f,x,\{2\}]"#,
        r#"\text{Map}[f,x,\{2\}]"#,
    ),
    (
        r#"Apply[f, x, List[1]]"#,
        r#"\mathrm{Apply}[f,x,\{1\}]"#,
        r#"\text{Apply}[f,x,\{1\}]"#,
    ),
    (
        r#"Apply[f, x, 1]"#,
        r#"\mathrm{Apply}[f,x,1]"#,
        r#"\text{Apply}[f,x,1]"#,
    ),
    (
        r#"Composition[f]"#,
        r#"\mathrm{Composition}[f]"#,
        r#"\text{Composition}[f]"#,
    ),
    (
        r#"Blank[f[y]]"#,
        r#"\mathrm{Blank}[f(y)]"#,
        r#"\text{Blank}[f(y)]"#,
    ),
    (
        r#"Blank[a, b]"#,
        r#"\mathrm{Blank}[a,b]"#,
        r#"\text{Blank}[a,b]"#,
    ),
    (
        r#"Pattern[x, Blank[f[y]]]"#,
        r#"x:\mathrm{Blank}[f(y)]"#,
        r#"x:\text{Blank}[f(y)]"#,
    ),
    (
        r#"Pattern[f[x], Blank[]]"#,
        r#"\mathrm{Pattern}[f(x),\_]"#,
        r#"\text{Pattern}[f(x),\_]"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[h]]]"#,
        r#"\mathrm{Optional}[\text{x$\_$h}]"#,
        r#"\text{Optional}[\text{x$\_$h}]"#,
    ),
    (
        r#"Optional[Blank[h]]"#,
        r#"\mathrm{Optional}[\text{$\_$h}]"#,
        r#"\text{Optional}[\text{$\_$h}]"#,
    ),
    (
        r#"Optional[Pattern[x, BlankSequence[]]]"#,
        r#"\mathrm{Optional}[\text{x$\_\_$}]"#,
        r#"\text{Optional}[\text{x$\_\_$}]"#,
    ),
    (
        r#"Optional[a, b]"#,
        r#"\mathrm{Optional}[a,b]"#,
        r#"\text{Optional}[a,b]"#,
    ),
    (
        r#"Optional[Pattern[x, Blank[]], b, c]"#,
        r#"\mathrm{Optional}[\text{x$\_$},b,c]"#,
        r#"\text{Optional}[\text{x$\_$},b,c]"#,
    ),
    (
        r#"PatternTest[Blank[], NumberQ]"#,
        r#"\_?\mathrm{NumberQ}"#,
        r#"\_?\text{NumberQ}"#,
    ),
    (
        r#"Repeated[a, 3]"#,
        r#"\mathrm{Repeated}[a,3]"#,
        r#"\text{Repeated}[a,3]"#,
    ),
    (
        r#"Alternatives[a]"#,
        r#"\mathrm{Alternatives}[a]"#,
        r#"\text{Alternatives}[a]"#,
    ),
    (
        r#"SlotSequence["a"]"#,
        r#"\mathrm{SlotSequence}[\text{a}]"#,
        r#"\text{SlotSequence}[\text{a}]"#,
    ),
    (
        r#"CompoundExpression[Null]"#,
        r#"\mathrm{CompoundExpression}[\mathrm{Null}]"#,
        r#"\text{CompoundExpression}[\text{Null}]"#,
    ),
    (
        r#"Inequality[a, SameQ, b]"#,
        r#"\mathrm{Inequality}[a,\mathrm{SameQ},b]"#,
        r#"\text{Inequality}[a,\text{SameQ},b]"#,
    ),
    // Deviation 13: nested `Flat` heads print flattened.
    (
        r#"And[a, And[b, c]]"#,
        r#"a\land b\land c"#,
        r#"a\land (b\land c)"#,
    ),
    (
        r#"Or[Or[a, b], c]"#,
        r#"a\lor b\lor c"#,
        r#"(a\lor b)\lor c"#,
    ),
    (r#"Dot[Dot[a, b], c]"#, r#"a.b.c"#, r#"(a.b).c"#),
    (
        r#"Composition[Composition[f, g], h]"#,
        r#"f\text{@*}g\text{@*}h"#,
        r#"(f\text{@*}g)\text{@*}h"#,
    ),
    (
        r#"StringExpression[StringExpression[a, b], c]"#,
        r#"a\sim\sim b\sim\sim c"#,
        r#"(a\sim \sim b)\sim \sim c"#,
    ),
    // Function notations are registered by the crates that define the functions.
    (
        r#"D[f, x]"#,
        r#"\mathrm{D}[f,x]"#,
        r#"\frac{\partial f}{\partial x}"#,
    ),
    // `\mapsto` and `\leftrightarrow` where Mathematica writes `\unicode{f4a1}` and `\unicode{f120}`, which only MathJax reads.
    (
        r#"Function[x, x][y]"#,
        r#"(x\mapsto x)(y)"#,
        r#"(x\unicode{f4a1}x)(y)"#,
    ),
    (
        r#"TwoWayRule[a, b]"#,
        r#"a\leftrightarrow b"#,
        r#"a\unicode{f120}b"#,
    ),
    (
        r#"TwoWayRule[a, Rule[b, c]]"#,
        r#"a\leftrightarrow(b\to c)"#,
        r#"a\unicode{f120}(b\to c)"#,
    ),
    (
        r#"Rule[TwoWayRule[a, b], c]"#,
        r#"a\leftrightarrow b\to c"#,
        r#"a\unicode{f120}b\to c"#,
    ),
    (
        r#"TwoWayRule[TwoWayRule[a, b], c]"#,
        r#"(a\leftrightarrow b)\leftrightarrow c"#,
        r#"(a\unicode{f120}b)\unicode{f120}c"#,
    ),
    (
        r#"Function[x, Plus[x, 1]]"#,
        r#"x\mapsto x+1"#,
        r#"x\unicode{f4a1}x+1"#,
    ),
    (
        r#"Function[List[x, y], Plus[x, y]]"#,
        r#"\{x,y\}\mapsto x+y"#,
        r#"\{x,y\}\unicode{f4a1}x+y"#,
    ),
    (
        r#"Function[x, Function[y, z]]"#,
        r#"x\mapsto y\mapsto z"#,
        r#"x\unicode{f4a1}y\unicode{f4a1}z"#,
    ),
    (
        r#"Function[x, Function[y]]"#,
        r#"x\mapsto y\&"#,
        r#"x\unicode{f4a1}y\&"#,
    ),
    (
        r#"Function[Function[y, z]]"#,
        r#"(y\mapsto z)\&"#,
        r#"(y\unicode{f4a1}z)\&"#,
    ),
    (
        r#"Function[x, Set[a, b]]"#,
        r#"x\mapsto a=b"#,
        r#"x\unicode{f4a1}a=b"#,
    ),
    (
        r#"Function[x, CompoundExpression[a, b]]"#,
        r#"x\mapsto(a;b)"#,
        r#"x\unicode{f4a1}(a;b)"#,
    ),
    (
        r#"Set[a, Function[x, y]]"#,
        r#"a=x\mapsto y"#,
        r#"a=x\unicode{f4a1}y"#,
    ),
    (
        r#"Rule[a, Function[x, y]]"#,
        r#"a\to(x\mapsto y)"#,
        r#"a\to (x\unicode{f4a1}y)"#,
    ),
    (
        r#"Set[Function[x, Set[a, b]], c]"#,
        r#"(x\mapsto a=b)=c"#,
        r#"(x\unicode{f4a1}a=b)=c"#,
    ),
    (
        r#"Set[Function[x, Function[y, SetDelayed[a, b]]], c]"#,
        r#"(x\mapsto y\mapsto a\text{:=}b)=c"#,
        r#"(x\unicode{f4a1}y\unicode{f4a1}a\text{:=}b)=c"#,
    ),
    (
        r#"Plus[Function[x, Set[a, b]], 1]"#,
        r#"(x\mapsto a=b)+1"#,
        r#"(x\unicode{f4a1}a=b)+1"#,
    ),
    (
        r#"Function[x, Put[a, "b"]]"#,
        r#"x\mapsto(a>>\text{b})"#,
        r#"x\unicode{f4a1}(a>>\text{b})"#,
    ),
    // Names and strings as in the rest of the text: Greek names as letters, a message tag as text.
    (
        r#"Plus[MessageName[f, "t"], 1]"#,
        r#"f\text{::}\text{t}+1"#,
        r#"f\text{::}t+1"#,
    ),
    (
        r#"MessageName[f, "$a"]"#,
        r#"f\text{::}\text{\$a}"#,
        r#"f\text{::}\text{$\$$a}"#,
    ),
    (
        r#"MessageName[f, "t"][x]"#,
        r#"f\text{::}\text{t}(x)"#,
        r#"f\text{::}t(x)"#,
    ),
    (
        r#"Pattern[alpha, Blank[]]"#,
        r#"\text{$\alpha\_$}"#,
        r#"\text{alpha$\_$}"#,
    ),
    (
        r#"Pattern[alpha, Blank[mu]]"#,
        r#"\text{$\alpha\_\mu$}"#,
        r#"\text{alpha$\_$mu}"#,
    ),
    (
        r#"Optional[Pattern[mu, Blank[]]]"#,
        r#"\text{$\mu\_$.}"#,
        r#"\text{mu$\_$.}"#,
    ),
    // A pure function in parentheses wherever an operator binds more tightly (Mathematica leaves some out).
    (r#"Plus[Function[a], 1]"#, r#"(a\&)+1"#, r#"a\&+1"#),
    (
        r#"Repeated[Function[a]]"#,
        r#"(a\&)\text{..}"#,
        r#"a\&\text{..}"#,
    ),
    (r#"Times[Function[a], b]"#, r#"(a\&) b"#, r#"a\& b"#),
    (r#"Dot[Function[a], b]"#, r#"(a\&).b"#, r#"a\&.b"#),
    (r#"Factorial[Function[a]]"#, r#"(a\&)!"#, r#"a\&!"#),
    (r#"Alternatives[Function[a], b]"#, r#"(a\&)|b"#, r#"a\&|b"#),
    (
        r#"Increment[Function[a]]"#,
        r#"(a\&)\text{++}"#,
        r#"a\&\text{++}"#,
    ),
    // Clearer than Mathematica's text.
    (
        r#"Times[-1, Rational[-1, 3]]"#,
        r#"-\left(-\frac{1}{3}\right)"#,
        r#"-\frac{-1}{3}"#,
    ),
    (
        r#"Times[a, Rational[-1, 3]]"#,
        r#"-\frac{a}{3}"#,
        r#"\frac{1}{3} a (-1)"#,
    ),
    (
        r#"Times[Rational[-2, 3], Plus[a, b]]"#,
        r#"-\frac{2 (a+b)}{3}"#,
        r#"-\frac{2}{3} (a+b)"#,
    ),
    (
        r#"Times[Rational[-1, 3], Plus[a, b]]"#,
        r#"-\frac{a+b}{3}"#,
        r#"-\frac{1}{3} (a+b)"#,
    ),
    (
        r#"Power[Pattern[x, Blank[]], 2]"#,
        r#"\text{x$\_$}^2"#,
        r#"\text{x$\_$}{}^2"#,
    ),
    (r#"Power[Blank[], 2]"#, r#"\_^2"#, r#"\_{}^2"#),
    (r#"Repeated[1.]"#, r#"(1.)\text{..}"#, r#"1.\text{..}"#),
];

/// Complex numbers in Mathematica's `TeXForm` (checked 2026-12-14): the
/// expression, RT-Math's text and Mathematica's, the same apart from
/// spaces TeX ignores.
const COMPLEX: &[(&str, &str, &str)] = &[
    (r#"Complex[1, 2]"#, r#"1+2 i"#, r#"1+2 i"#),
    (r#"Complex[0, 2]"#, r#"2 i"#, r#"2 i"#),
    (r#"Complex[0, -2]"#, r#"-2 i"#, r#"-2 i"#),
    (r#"Complex[-1, -2]"#, r#"-1-2 i"#, r#"-1-2 i"#),
    (r#"Complex[-1, 1]"#, r#"-1+i"#, r#"-1+i"#),
    (r#"Complex[0, 1]"#, r#"i"#, r#"i"#),
    (r#"Complex[0, -1]"#, r#"-i"#, r#"-i"#),
    (
        r#"Complex[0, Rational[1, 2]]"#,
        r#"\frac{i}{2}"#,
        r#"\frac{i}{2}"#,
    ),
    (
        r#"Complex[0, Rational[-1, 2]]"#,
        r#"-\frac{i}{2}"#,
        r#"-\frac{i}{2}"#,
    ),
    (
        r#"Complex[0, Rational[3, 2]]"#,
        r#"\frac{3 i}{2}"#,
        r#"\frac{3 i}{2}"#,
    ),
    (
        r#"Complex[0, Rational[-5, 3]]"#,
        r#"-\frac{5 i}{3}"#,
        r#"-\frac{5 i}{3}"#,
    ),
    (
        r#"Complex[Rational[1, 2], Rational[-3, 2]]"#,
        r#"\frac{1}{2}-\frac{3 i}{2}"#,
        r#"\frac{1}{2}-\frac{3 i}{2}"#,
    ),
    (
        r#"Complex[Rational[1, 3], Rational[2, 3]]"#,
        r#"\frac{1}{3}+\frac{2 i}{3}"#,
        r#"\frac{1}{3}+\frac{2 i}{3}"#,
    ),
    (
        r#"Complex[2, Rational[1, 3]]"#,
        r#"2+\frac{i}{3}"#,
        r#"2+\frac{i}{3}"#,
    ),
    (
        r#"Complex[-5, Rational[-1, 3]]"#,
        r#"-5-\frac{i}{3}"#,
        r#"-5-\frac{i}{3}"#,
    ),
    (
        r#"Complex[1, 2.`30]"#,
        r#"1+2.00000000000000000000000000000 i"#,
        r#"1+2.00000000000000000000000000000 i"#,
    ),
    (
        r#"Complex[0, 1.`30]"#,
        r#"1.00000000000000000000000000000 i"#,
        r#"1.00000000000000000000000000000 i"#,
    ),
    (
        r#"Complex[-1.`20, 0.5`20]"#,
        r#"-1.0000000000000000000+0.50000000000000000000 i"#,
        r#"-1.0000000000000000000+0.50000000000000000000 i"#,
    ),
    (
        r#"Complex[1.5`20, -2.`30]"#,
        r#"1.5000000000000000000-2.00000000000000000000000000000 i"#,
        r#"1.5000000000000000000-2.00000000000000000000000000000 i"#,
    ),
    (r#"Plus[Complex[1, 2], x]"#, r#"(1+2 i)+x"#, r#"(1+2 i)+x"#),
    (r#"Plus[x, Complex[1, 2]]"#, r#"x+(1+2 i)"#, r#"x+(1+2 i)"#),
    (r#"Plus[Complex[0, 2], x]"#, r#"2 i+x"#, r#"2 i+x"#),
    (r#"Plus[Complex[0, -2], x]"#, r#"-2 i+x"#, r#"-2 i+x"#),
    (r#"Plus[x, Complex[0, -2]]"#, r#"x-2 i"#, r#"x-2 i"#),
    (
        r#"Plus[x, Complex[-1, -2]]"#,
        r#"x-(1+2 i)"#,
        r#"x-(1+2 i)"#,
    ),
    (r#"Plus[x, Complex[1, -2]]"#, r#"x+(1-2 i)"#, r#"x+(1-2 i)"#),
    (r#"Plus[x, Complex[-1, 2]]"#, r#"x-(1-2 i)"#, r#"x-(1-2 i)"#),
    (
        r#"Plus[x, Complex[0, Rational[-1, 2]]]"#,
        r#"x-\frac{i}{2}"#,
        r#"x-\frac{i}{2}"#,
    ),
    (
        r#"Plus[x, Complex[0, Rational[-3, 2]]]"#,
        r#"x-\frac{3 i}{2}"#,
        r#"x-\frac{3 i}{2}"#,
    ),
    (
        r#"Plus[x, Complex[0, -2.`30]]"#,
        r#"x-2.00000000000000000000000000000 i"#,
        r#"x-2.00000000000000000000000000000 i"#,
    ),
    (
        r#"Plus[x, Complex[Rational[-1, 2], -1]]"#,
        r#"x-\left(\frac{1}{2}+i\right)"#,
        r#"x-\left(\frac{1}{2}+i\right)"#,
    ),
    (
        r#"Plus[x, Complex[-1., -2.]]"#,
        r#"x-(1.+2. i)"#,
        r#"x-(1.+2. i)"#,
    ),
    (
        r#"Plus[x, Times[Complex[0, -2], y]]"#,
        r#"x-2 i y"#,
        r#"x-2 i y"#,
    ),
    (
        r#"Plus[x, Times[Complex[-1, -2], y]]"#,
        r#"x-(1+2 i) y"#,
        r#"x-(1+2 i) y"#,
    ),
    (
        r#"Plus[x, Times[Complex[1, -2], y]]"#,
        r#"x+(1-2 i) y"#,
        r#"x+(1-2 i) y"#,
    ),
    (
        r#"Plus[x, Times[Complex[-1, 2], y]]"#,
        r#"x-(1-2 i) y"#,
        r#"x-(1-2 i) y"#,
    ),
    (
        r#"Plus[x, Times[Complex[0, Rational[-1, 2]], y]]"#,
        r#"x-\frac{i y}{2}"#,
        r#"x-\frac{i y}{2}"#,
    ),
    (
        r#"Plus[x, Times[Complex[0, Rational[-3, 2]], y]]"#,
        r#"x-\frac{3 i y}{2}"#,
        r#"x-\frac{3 i y}{2}"#,
    ),
    (
        r#"Plus[x, Times[Complex[0, -2.`30], y]]"#,
        r#"x-2.00000000000000000000000000000 i y"#,
        r#"x-2.00000000000000000000000000000 i y"#,
    ),
    (
        r#"Plus[x, Times[Complex[Rational[-1, 2], -1], y]]"#,
        r#"x-\left(\frac{1}{2}+i\right) y"#,
        r#"x-\left(\frac{1}{2}+i\right) y"#,
    ),
    (
        r#"Plus[Times[Complex[-1, -2], x], y]"#,
        r#"(-1-2 i) x+y"#,
        r#"(-1-2 i) x+y"#,
    ),
    (r#"Times[Complex[1, 2], x]"#, r#"(1+2 i) x"#, r#"(1+2 i) x"#),
    (r#"Times[Complex[0, 2], x]"#, r#"2 i x"#, r#"2 i x"#),
    (r#"Times[Complex[0, -2], x]"#, r#"-2 i x"#, r#"-2 i x"#),
    (r#"Times[Complex[0, 1], x]"#, r#"i x"#, r#"i x"#),
    (r#"Times[Complex[0, -1], x]"#, r#"-i x"#, r#"-i x"#),
    (
        r#"Times[Complex[0, Rational[1, 2]], x]"#,
        r#"\frac{i x}{2}"#,
        r#"\frac{i x}{2}"#,
    ),
    (
        r#"Times[Complex[0, Rational[-1, 2]], x]"#,
        r#"-\frac{i x}{2}"#,
        r#"-\frac{i x}{2}"#,
    ),
    (
        r#"Times[Complex[0, Rational[-3, 2]], x]"#,
        r#"-\frac{3 i x}{2}"#,
        r#"-\frac{3 i x}{2}"#,
    ),
    (
        r#"Times[Complex[0, -2.`30], x]"#,
        r#"-2.00000000000000000000000000000 i x"#,
        r#"-2.00000000000000000000000000000 i x"#,
    ),
    (
        r#"Times[Complex[Rational[1, 2], Rational[-3, 2]], x]"#,
        r#"\left(\frac{1}{2}-\frac{3 i}{2}\right) x"#,
        r#"\left(\frac{1}{2}-\frac{3 i}{2}\right) x"#,
    ),
    (
        r#"Times[Complex[Rational[-1, 2], -1], x]"#,
        r#"\left(-\frac{1}{2}-i\right) x"#,
        r#"\left(-\frac{1}{2}-i\right) x"#,
    ),
    (
        r#"Times[Complex[-1, -2], x]"#,
        r#"(-1-2 i) x"#,
        r#"(-1-2 i) x"#,
    ),
    (
        r#"Times[Complex[1, -2], x]"#,
        r#"(1-2 i) x"#,
        r#"(1-2 i) x"#,
    ),
    (
        r#"Times[Complex[-1, 2], x]"#,
        r#"(-1+2 i) x"#,
        r#"(-1+2 i) x"#,
    ),
    (
        r#"Times[Complex[-1., -2.], x]"#,
        r#"(-1.-2. i) x"#,
        r#"(-1.-2. i) x"#,
    ),
    (
        r#"Times[x, Complex[0, Rational[1, 2]]]"#,
        r#"\frac{x i}{2}"#,
        r#"\frac{x i}{2}"#,
    ),
    (r#"Times[Complex[0, 1], x, y]"#, r#"i x y"#, r#"i x y"#),
    (r#"Times[x, y, Complex[0, 1]]"#, r#"x y i"#, r#"x y i"#),
    (r#"Times[2, Complex[0, 1]]"#, r#"2 i"#, r#"2 i"#),
    (
        r#"Times[2, Complex[0, Rational[1, 2]]]"#,
        r#"\frac{2 i}{2}"#,
        r#"\frac{2 i}{2}"#,
    ),
    (
        r#"Times[Complex[0, Rational[1, 2]], 2]"#,
        r#"\frac{i 2}{2}"#,
        r#"\frac{i 2}{2}"#,
    ),
    (r#"Times[-1, Complex[1, 2]]"#, r#"-(1+2 i)"#, r#"-(1+2 i)"#),
    (
        r#"Times[x, Power[Complex[1, 2], -1]]"#,
        r#"\frac{x}{1+2 i}"#,
        r#"\frac{x}{1+2 i}"#,
    ),
    (
        r#"Times[Complex[1, 2], Power[x, -1]]"#,
        r#"\frac{1+2 i}{x}"#,
        r#"\frac{1+2 i}{x}"#,
    ),
    (
        r#"Times[x, Power[Complex[0, 2], -1]]"#,
        r#"\frac{x}{2 i}"#,
        r#"\frac{x}{2 i}"#,
    ),
    (
        r#"Times[x, Power[Complex[0, -2], -1]]"#,
        r#"-\frac{x}{2 i}"#,
        r#"-\frac{x}{2 i}"#,
    ),
    (r#"Power[x, Complex[1, 2]]"#, r#"x^{1+2 i}"#, r#"x^{1+2 i}"#),
    (r#"Power[Complex[1, 2], x]"#, r#"(1+2 i)^x"#, r#"(1+2 i)^x"#),
    (r#"Power[Complex[0, 2], x]"#, r#"(2 i)^x"#, r#"(2 i)^x"#),
    (r#"Power[x, Complex[0, 2]]"#, r#"x^{2 i}"#, r#"x^{2 i}"#),
    (r#"Power[Complex[0, 1], x]"#, r#"i^x"#, r#"i^x"#),
    (r#"Power[x, Complex[0, 1]]"#, r#"x^i"#, r#"x^i"#),
    (r#"Power[x, Complex[0, -2]]"#, r#"x^{-2 i}"#, r#"x^{-2 i}"#),
    (
        r#"Power[x, Complex[0, Rational[-1, 2]]]"#,
        r#"x^{-i/2}"#,
        r#"x^{-i/2}"#,
    ),
    (
        r#"Power[x, Complex[0, Rational[3, 2]]]"#,
        r#"x^{3 i/2}"#,
        r#"x^{3 i/2}"#,
    ),
    (
        r#"Power[x, Complex[0, Rational[-3, 2]]]"#,
        r#"x^{-3 i/2}"#,
        r#"x^{-3 i/2}"#,
    ),
    (
        r#"Power[x, Times[Complex[0, -2], y]]"#,
        r#"x^{-2 i y}"#,
        r#"x^{-2 i y}"#,
    ),
    (
        r#"Power[x, Times[Complex[0, Rational[1, 2]], y]]"#,
        r#"x^{\frac{i y}{2}}"#,
        r#"x^{\frac{i y}{2}}"#,
    ),
    (r#"Power[Complex[1, 2], 2]"#, r#"(1+2 i)^2"#, r#"(1+2 i)^2"#),
    (r#"Power[Complex[0, -2], 2]"#, r#"(-2 i)^2"#, r#"(-2 i)^2"#),
    (r#"Power[Complex[0, 1], 2]"#, r#"i^2"#, r#"i^2"#),
    (
        r#"Power[Complex[0, Rational[1, 2]], 2]"#,
        r#"\left(\frac{i}{2}\right)^2"#,
        r#"\left(\frac{i}{2}\right)^2"#,
    ),
    (
        r#"Sqrt[Complex[1, 2]]"#,
        r#"\sqrt{1+2 i}"#,
        r#"\sqrt{1+2 i}"#,
    ),
    (
        r#"Sqrt[Complex[0, Rational[1, 2]]]"#,
        r#"\sqrt{\frac{i}{2}}"#,
        r#"\sqrt{\frac{i}{2}}"#,
    ),
    (r#"Complex[1, 2][x]"#, r#"(1+2 i)(x)"#, r#"(1+2 i)(x)"#),
    (
        r#"f[Complex[1, 2], Complex[0, -2]]"#,
        r#"f(1+2 i,-2 i)"#,
        r#"f(1+2 i,-2 i)"#,
    ),
    (
        r#"f[Complex[0, Rational[1, 2]]]"#,
        r#"f\left(\frac{i}{2}\right)"#,
        r#"f\left(\frac{i}{2}\right)"#,
    ),
    (
        r#"List[Complex[1, 2], Complex[0, 2]]"#,
        r#"\{1+2 i,2 i\}"#,
        r#"\{1+2 i,2 i\}"#,
    ),
    (
        r#"List[Complex[0, Rational[1, 2]], Complex[0, Rational[3, 2]]]"#,
        r#"\left\{\frac{i}{2},\frac{3 i}{2}\right\}"#,
        r#"\left\{\frac{i}{2},\frac{3 i}{2}\right\}"#,
    ),
    (r#"Equal[x, Complex[1, 2]]"#, r#"x=1+2 i"#, r#"x=1+2 i"#),
    (
        r#"Rule[Complex[1, 2], Complex[0, 2]]"#,
        r#"1+2 i\to2 i"#,
        r#"1+2 i\to 2 i"#,
    ),
];

/// Where RT-Math writes complex numbers differently: no `\,` after a
/// machine real part (as for real sums, `1.5+x`), small parts as numbers,
/// and Mathematica's misplaced signs and coefficients put right.
const COMPLEX_DEVIATIONS: &[(&str, &str, &str)] = &[
    // In the canonical order, so printed in the user order (see
    // `DEVIATIONS`).
    (
        r#"Plus[x, Times[-1, Complex[1, 2]]]"#,
        r#"-(1+2 i)+x"#,
        r#"x-(1+2 i)"#,
    ),
    (
        r#"Plus[x, Times[-1, Complex[0, -1]]]"#,
        r#"-(-i)+x"#,
        r#"x--i"#,
    ),
    (r#"Complex[1., 2.]"#, r#"1.+2. i"#, r#"1.\, +2. i"#),
    (r#"Complex[1., -2.]"#, r#"1.-2. i"#, r#"1.\, -2. i"#),
    (r#"Complex[1., 1.]"#, r#"1.+1. i"#, r#"1.\, +1. i"#),
    (r#"Complex[0., 1.]"#, r#"0.+1. i"#, r#"0.\, +1. i"#),
    (r#"Complex[0., -1.]"#, r#"0.-1. i"#, r#"0.\, -1. i"#),
    (
        r#"Plus[Complex[1., 2.], x]"#,
        r#"(1.+2. i)+x"#,
        r#"(1.\, +2. i)+x"#,
    ),
    (
        r#"Plus[x, Times[Complex[-1., -2.], y]]"#,
        r#"x-(1.+2. i) y"#,
        r#"x-(1.\, +2. i) y"#,
    ),
    (
        r#"Times[Complex[1., 2.], x]"#,
        r#"(1.+2. i) x"#,
        r#"(1.\, +2. i) x"#,
    ),
    (
        r#"Times[Complex[0., -2.], x]"#,
        r#"(0.-2. i) x"#,
        r#"(0.\, -2. i) x"#,
    ),
    (
        r#"Power[x, Complex[0., 2.]]"#,
        r#"x^{0.+2. i}"#,
        r#"x^{0.\, +2. i}"#,
    ),
    (
        r#"Complex[1.5*^20, 2.*^-20]"#,
        r#"1.5\times 10^{20}+2.\times 10^{-20} i"#,
        r#"1.5\times 10^{20}+\text{2.$\grave{ }$*${}^{\wedge}$-20} i"#,
    ),
    (r#"Times[x, Complex[0, -2]]"#, r#"x (-2 i)"#, r#"x (-2) i"#),
    (
        r#"Power[x, Complex[0, Rational[1, 2]]]"#,
        r#"x^{i/2}"#,
        r#"x^{1 i/2}"#,
    ),
    (
        r#"Power[x, Times[Complex[-1, -2], Power[y, -1]]]"#,
        r#"x^{\frac{-1-2 i}{y}}"#,
        r#"x^{-1-2 i/y}"#,
    ),
];

/// `src` with each `Rational[n, d]` of integers and `Complex[re, im]` of
/// numbers read as the number, and `Association[rule, ...]` outside `Hold`
/// as the association, as Mathematica evaluates them.
fn numbers(e: &Expr) -> Expr {
    numbers_in(e, false)
}

/// [`numbers`], inside a `Hold` if `held`.
fn numbers_in(e: &Expr, held: bool) -> Expr {
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    let held = held
        || [system::Hold, system::HoldForm, system::HoldComplete]
            .iter()
            .any(|&h| head.is_symbol(h));
    if head.is_symbol(system::Rational)
        && let [n, d] = args
        && let (Some(n), Some(d)) = (
            n.as_number().and_then(Number::as_integer),
            d.as_number().and_then(Number::as_integer),
        )
        && let Ok(q) = Rational::new(n.clone(), d.clone())
    {
        return Expr::number(q);
    }
    let args: Vec<Expr> = args.iter().map(|arg| numbers_in(arg, held)).collect();
    if head.is_symbol(system::Complex)
        && let [re, im] = args.as_slice()
        && let (Some(re), Some(im)) = (re.as_number(), im.as_number())
    {
        return Expr::number(Number::complex(re.clone(), im.clone()).unwrap());
    }
    if head.is_symbol(system::Association)
        && !held
        && let Ok(association) = Expr::association(args.iter().cloned())
    {
        return association;
    }
    Expr::normal(numbers_in(head, held), args)
}

/// Associations, which Mathematica writes with the private-use characters
/// U+F113 and U+F114 that no TeX font has (checked 2026-12-14): RT-Math
/// writes `\langle|` and `|\rangle`, and grows them around tall contents as
/// it grows list braces. A held `Association[...]` is a plain call.
const ASSOCIATION_DEVIATIONS: &[(&str, &str, &str)] = &[
    (
        r#"Association[Rule[a, 1], RuleDelayed[b, Power[x, 2]]]"#,
        r#"\left\langle|a\to1,b:\to x^2|\right\rangle"#,
        r#"\unicode{f113}a\to 1,b:\to x^2\unicode{f114}"#,
    ),
    (
        r#"Association[Rule["k", List[1, 2]]]"#,
        r#"\langle|\text{k}\to\{1,2\}|\rangle"#,
        r#"\unicode{f113}\text{k}\to \{1,2\}\unicode{f114}"#,
    ),
    (
        r#"Association[]"#,
        r#"\langle||\rangle"#,
        r#"\unicode{f113}\unicode{f114}"#,
    ),
    (
        r#"ff[Association[Rule[a, 1]]]"#,
        r#"\mathit{ff}(\langle|a\to1|\rangle)"#,
        r#"\text{ff}(\unicode{f113}a\to 1\unicode{f114})"#,
    ),
    (
        r#"Association[Rule[a, Association[Rule[b, 1]]]]"#,
        r#"\langle|a\to\langle|b\to1|\rangle|\rangle"#,
        r#"\unicode{f113}a\to \unicode{f113}b\to 1\unicode{f114}\unicode{f114}"#,
    ),
    (
        r#"List[Association[Rule[a, 1]]]"#,
        r#"\{\langle|a\to1|\rangle\}"#,
        r#"\{\unicode{f113}a\to 1\unicode{f114}\}"#,
    ),
    (
        r#"Association[Rule[a, Sqrt[x]]]"#,
        r#"\left\langle|a\to\sqrt{x}|\right\rangle"#,
        r#"\unicode{f113}a\to \sqrt{x}\unicode{f114}"#,
    ),
    (
        r#"Association[Rule[a, Times[x, Power[y, -1]]]]"#,
        r#"\left\langle|a\to\frac{x}{y}|\right\rangle"#,
        r#"\unicode{f113}a\to \frac{x}{y}\unicode{f114}"#,
    ),
    (
        r#"Hold[Association[Rule[a, 1]]]"#,
        r#"\mathrm{Hold}[\mathrm{Association}[a\to1]]"#,
        r#"\text{Hold}[\text{Association}[a\to 1]]"#,
    ),
];

#[test]
fn association_deviations() {
    for &(src, expected, mathematica) in ASSOCIATION_DEVIATIONS {
        assert_eq!(tex_with_numbers(src), expected, "{src}");
        assert_ne!(tokens(expected), tokens(mathematica), "{src}");
    }
}

fn tex_with_numbers(src: &str) -> String {
    let ctx = Contexts::default();
    let e = parse(src, &ctx).unwrap_or_else(|e| panic!("{src}: {e}"));
    tex_form(&numbers(&e), &ctx).to_string()
}

#[test]
fn operators_typeset_as_in_mathematica() {
    for &(src, expected, mathematica) in OPERATORS {
        assert_eq!(tex_with_numbers(src), expected, "{src}");
        assert_eq!(tokens(expected), tokens(mathematica), "{src}");
    }
}

#[test]
fn complex_numbers_typeset_as_in_mathematica() {
    for &(src, expected, mathematica) in COMPLEX {
        assert_eq!(tex_with_numbers(src), expected, "{src}");
        assert_eq!(tokens(expected), tokens(mathematica), "{src}");
    }
}

#[test]
fn complex_deviations() {
    for &(src, expected, mathematica) in COMPLEX_DEVIATIONS {
        assert_eq!(tex_with_numbers(src), expected, "{src}");
        assert_ne!(tokens(expected), tokens(mathematica), "{src}");
    }
}

#[test]
fn operator_deviations() {
    for &(src, expected, mathematica) in OPERATOR_DEVIATIONS {
        assert_eq!(tex_with_numbers(src), expected, "{src}");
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
    assert_eq!(tex("Pi f[x]"), r"\pi f(x)");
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
    // A negative exponent goes in the denominator, as Mathematica puts it.
    let product = Expr::normal(system::Times, [x(), power(q(-2, 3))]);
    assert_eq!(tex_of(&product), r"\frac{x}{x^{2/3}}");
    let product = Expr::normal(
        system::Times,
        [Expr::number(Number::from(3)), power(q(-1, 2))],
    );
    assert_eq!(tex_of(&product), r"\frac{3}{\sqrt{x}}");
    // So does the sign of a negative number in the numerator.
    let product = Expr::normal(system::Times, [x(), q(-1, 3)]);
    assert_eq!(tex_of(&product), r"-\frac{x}{3}");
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
    // Operators: `x\mapsto x\mapsto\dots`; `\neg(\neg(\dots))`, as
    // Mathematica writes it, and rules grouped the wrong way, each in
    // parentheses.
    let mut functions = x.clone();
    let mut nots = x.clone();
    let mut rules = x.clone();
    for _ in 0..depth {
        functions = Expr::normal(system::Function, [x.clone(), functions]);
        nots = Expr::normal(system::Not, [nots]);
        rules = Expr::normal(system::Rule, [rules, x.clone()]);
    }
    let printed = tex_of(&functions);
    assert_eq!(printed.len(), depth * r"x\mapsto ".len() + 1);
    // `\neg x` innermost, with a space in place of the last parentheses.
    assert_eq!(tex_of(&nots).len(), depth * r"\neg()".len());
    let printed = tex_of(&rules);
    assert!(balanced(&printed));
    assert!(printed.starts_with("((("));
}

// --- Random expressions ----------------------------------------------------------

fn leaf() -> impl Strategy<Value = Expr> {
    const NAMES: [&str; 17] = [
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
        "System`Null",
        "System`All",
        "System`Less",
        "System`LessEqual",
        "TexTest`z",
    ];
    let symbol = proptest::sample::select(&NAMES[..])
        .prop_map(|s| Expr::symbol(SymbolId::intern(s).unwrap()));
    let number = proptest::sample::select(
        &[
            "0",
            "1",
            "2",
            "12",
            "-1",
            "-2",
            "1.5",
            "-1.5",
            "1.",
            "2.5`20",
            "-2.5`20",
            "1.*^-20",
            "1.5*^20",
            "1/2",
            "-1/2",
            "1/3",
            "-2/3",
            "1|2",
            "0|1",
            "0|-1",
            "0|-2",
            "-1|-2",
            "1|-2",
            "0|1/2",
            "0|-3/2",
            "1/2|-3/2",
            "-1/2|-1",
            "1.|-2.",
            "-1.|-2.",
            "0.|2.",
            "0|2.5`20",
            "1.5*^20|2.*^-20",
        ][..],
    )
    .prop_map(|s| {
        let real = |s: &str| -> Number {
            match s.split_once('/') {
                Some((n, d)) => Rational::new(n.parse().unwrap(), d.parse().unwrap())
                    .unwrap()
                    .into(),
                None => s.parse().unwrap(),
            }
        };
        // `re|im` is a complex number.
        Expr::number(match s.split_once('|') {
            Some((re, im)) => Number::complex(real(re), real(im)).unwrap(),
            None => real(s),
        })
    });
    let string = proptest::sample::select(&["t", "a b", "_$%#&{}~^\\\"", "α\n", "", "a.m"][..])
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
    const OPERATORS: [&str; 54] = [
        "System`Rule",
        "System`RuleDelayed",
        "System`TwoWayRule",
        "System`Set",
        "System`SetDelayed",
        "System`UpSet",
        "System`TagSet",
        "System`TagUnset",
        "System`AddTo",
        "System`Equal",
        "System`Less",
        "System`SameQ",
        "System`Inequality",
        "System`Element",
        "System`And",
        "System`Or",
        "System`Not",
        "System`Dot",
        "System`NonCommutativeMultiply",
        "System`StringJoin",
        "System`StringExpression",
        "System`Alternatives",
        "System`Factorial",
        "System`Factorial2",
        "System`Increment",
        "System`PreIncrement",
        "System`Decrement",
        "System`Unset",
        "System`Repeated",
        "System`RepeatedNull",
        "System`Part",
        "System`Span",
        "System`CompoundExpression",
        "System`MessageName",
        "System`Blank",
        "System`BlankSequence",
        "System`Pattern",
        "System`Optional",
        "System`PatternTest",
        "System`Condition",
        "System`Slot",
        "System`SlotSequence",
        "System`Out",
        "System`Function",
        "System`Map",
        "System`Apply",
        "System`MapApply",
        "System`Composition",
        "System`RightComposition",
        "System`ReplaceAll",
        "System`ReplaceRepeated",
        "System`Get",
        "System`Put",
        "System`PutAppend",
    ];
    let symbol = |s: &&str| Expr::symbol(SymbolId::intern(s).unwrap());
    let named = proptest::sample::select(&HEADS[..]).prop_map(move |s| symbol(&s));
    let operator = proptest::sample::select(&OPERATORS[..]).prop_map(move |s| symbol(&s));
    prop_oneof![4 => named, 4 => operator, 1 => leaf()]
}

fn tree() -> impl Strategy<Value = Expr> {
    leaf().prop_recursive(5, 64, 4, |inner| {
        let derivative = Expr::symbol(system::Derivative);
        prop_oneof![
            8 => (head(), proptest::collection::vec(inner.clone(), 0..4))
                .prop_map(|(h, args)| Expr::normal(h, args)),
            2 => (inner.clone(), proptest::collection::vec(inner.clone(), 0..3))
                .prop_map(|(h, args)| Expr::normal(h, args)),
            // `Derivative[n][f]`.
            1 => (proptest::collection::vec(inner.clone(), 1..3), inner)
                .prop_map(move |(orders, f)| {
                    Expr::normal(Expr::normal(derivative.clone(), orders), [f])
                }),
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
        .chain(OPERATORS)
        .chain(OPERATOR_DEVIATIONS)
        .chain(COMPLEX)
        .chain(COMPLEX_DEVIATIONS)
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

/// Infinities: inputs, our text and Mathematica's `TeXForm` (checked
/// 2026-12-16). A direction other than a positive real is a factor.
const INFINITIES: &[(&str, &str, &str)] = &[
    ("DirectedInfinity[1]", r"\infty", r"\infty"),
    ("DirectedInfinity[1.]", r"\infty", r"\infty"),
    ("DirectedInfinity[-1]", r"-\infty", r"-\infty"),
    ("Plus[a, DirectedInfinity[-1]]", r"a+-\infty", r"a+-\infty "),
    (
        "Plus[a, Times[-1, DirectedInfinity[1]]]",
        r"a-\infty",
        r"a-\infty ",
    ),
    (
        "Times[x, DirectedInfinity[-1]]",
        r"x (-\infty)",
        r"x (-\infty )",
    ),
    ("Times[x, DirectedInfinity[1]]", r"x \infty", r"x \infty"),
    (
        "Power[DirectedInfinity[-1], x]",
        r"(-\infty)^x",
        r"(-\infty )^x",
    ),
    (
        "Power[x, DirectedInfinity[-1]]",
        r"x^{-\infty}",
        r"x^{-\infty }",
    ),
    ("f[DirectedInfinity[-1]]", r"f(-\infty)", r"f(-\infty )"),
    ("DirectedInfinity[x]", r"x \infty", r"x \infty"),
    ("DirectedInfinity[Complex[0, 1]]", r"i \infty", r"i \infty"),
    (
        "Times[x, DirectedInfinity[Complex[0, 1]]]",
        r"x (i \infty)",
        r"x (i \infty )",
    ),
    (
        "DirectedInfinity[Complex[0, -1]]",
        r"(-i) \infty",
        r"(-i) \infty",
    ),
    (
        "DirectedInfinity[]",
        r"\text{ComplexInfinity}",
        r"\text{ComplexInfinity}",
    ),
];

#[test]
fn infinities_as_in_mathematica() {
    for &(src, expected, mathematica) in INFINITIES {
        assert_eq!(tex_with_numbers(src), expected, "{src}");
        assert_eq!(tokens(expected), tokens(mathematica), "{src}");
    }
}
