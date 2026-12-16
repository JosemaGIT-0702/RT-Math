// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Random lists of sums, products and powers, as Mathematica 15 sorts them
/// (`SeedRandom[8203]`, products of 1 to 3 powers of `a`, `b`, `c`, `x`,
/// `y`, `X`, `xa`, `f[x]`, `f[a, b]`, `g[y]`, `"s"`, `"T"`, numbers and
/// `Sqrt[2]`, sums of 1 to 3 of them).
const SORTED: &[&str] = &[
    r#"{1/(2*Sqrt[2]), "T" + a^(1 + y), 4 + 3^y + (Sqrt[2]*c)/b, 1/4 + Sqrt[a] - 4*x^2, Sqrt[2] + Sqrt[c]*x*xa, c + ("s"*xa^y)/3, -(Sqrt[f[x]]/x), Sqrt[2]*c*f[x]^3 - "T"/f[a, b], y/x + f[a, b]^2/(x^2*g[y]^2), X^3/xa^2 + 2^(1/4)*a^3*Sqrt[g[y]], 2*"s"^3 + a^3/Sqrt[2] + (I*Sqrt[g[y]])/y, x^3 + I*"T"^2*g[y]^y}"#,
    r#"{1/4, 2^(y/2) + "T"^6, -b^(-1) + c/"T", I^y*Sqrt[2]*xa^2, ("s"^3*x^2)/Sqrt[2] + b*c*X + xa^3/4, 81 + (-1)^(1/4)*xa^3, y, -1/2 + 2*f[x]^(3 + y), 1/(2^y*c) + f[x]^2/f[a, b], -((-1)^y*b) + Sqrt[2]*f[a, b]^3, (-1)^(1/4)*xa + c^3/("T"^2*f[x]) + Sqrt[2]*f[a, b]^3, 2*Sqrt[2] + f[a, b] + "s"^3*g[y]}"#,
    r#"{Sqrt[2], a^3/2, (a*c^2)/Sqrt[2], 2*I^y*Sqrt[2] + a*Sqrt[X], 9/b^2 + x^2/2 + xa^y, 4*a^3 + (9*xa^2)/f[x]^2, X/2 + f[x]^3/c, I + f[a, b]^(-1), a^2*b^y*f[a, b], (27*f[a, b])/xa^2, Sqrt[2]/c + (b*f[a, b])/"T" + (Sqrt[2]*f[a, b])/g[y], (-1)^y + b*y + ((-1)^y*g[y]^2)/8}"#,
    r#"{(2*Sqrt[2])/3 + 27*I^y*a, 9 + (9*a)/"T"^2, -("s"^y*Sqrt[c]), Sqrt["s"] + X^(-2), -I + Sqrt[6] + y^3, -2 + 8*b + a/f[x]^2, 2^(1/4) - 2^(1/4)/b^2 + 1/(X^2*f[x]), a/c + Sqrt[xa]*y + f[x], -3 + "T"^2/a + "s"*f[x], 2 + (Sqrt[f[x]]*f[a, b])/y, -(b/f[x]^2) + (Sqrt[2]*f[x])/"s" + f[x]*f[a, b], 1/9 + (27*f[a, b]^y)/x^2}"#,
    r#"{Sqrt[2], 3*"T"^y - X^(-1), 2*Sqrt[2]*a^y + c^3/2 - y^(-2), -1 + y^(-2), "s"^y*y^y, -x + y^y/xa^2, Sqrt[2] + Sqrt[f[x]], X/4 + "T"*Sqrt[X]*f[x]^y, 8*I + x/f[a, b], f[a, b], 1/8 + "s"*"T" + c^y/(x*g[y]^2), 1/2 + (a*Sqrt[g[y]])/y^2}"#,
    r#"{(-1)^(1/4) + "T"^(-2) + "T", a^y, "T" + X^y, Sqrt[2]*X^y + (2*Sqrt[2])/xa, "s"^3*b + "s"*X^2 + (2*Sqrt[2])/(a^2*f[x]), X^(-2) + (Sqrt["s"]*c^3)/X + f[x], (x*f[a, b])/X, 2^(-3 + y/2) + (I^y*f[a, b]^2)/b^2, "T"^y/y^2 + "T"^2*y^2*f[x] + (y*f[x])/g[y], X^(-1) + (y^2*Sqrt[g[y]])/4, x*g[y], b + g[y]}"#,
    r#"{(-1)^(1/4), a^(-1) + b^2 - b^y*Sqrt[c], c^y/b, c*Sqrt[x], 2*3^y + I/X^2 + (2*Sqrt[2])/X, 2*Sqrt[2]*a*xa^2, "s"^(1 + y)*x^2 - X/Sqrt[2] + X^(3/2)*Sqrt[y], -("T"^3*f[x]^3), -(f[a, b]^3/"T"), -1/8*x^2 + I*"T"*f[x]^2 + I*Sqrt[2]*f[a, b], xa^(-1) + ("T"^y*f[a, b])/c, xa^y + Sqrt[f[a, b]]/X^2 + a^2*g[y]}"#,
    r#"{("s"*a^2)/Sqrt[2], 4*b^2 + (a*b^2)/"T"^2, 4 + b + (2*Sqrt[2])/c, c/9 + (Sqrt[3]*a)/X, "T"/X, I - xa, I - Sqrt[2] + xa, X^(-2) + "T"*y, x*y + f[x], -X^(-1) + f[a, b]^(-2) - I*Sqrt[f[a, b]], -g[y]^3, xa^(-1) + g[y]}"#,
    r#"{Sqrt[2] + "s", X^2, "s"^2/x + X^(-1) + (-1)^y*c^y*X^y, (3*xa)/4, x/(2*y^2), 3^y + c*Sqrt[x]*X + Sqrt[f[x]]/("T"^2*c^2), -c^y + x/2 + f[x], a^y + xa^2 + (Sqrt[2]*f[x])/y, "s"/2 + c^(-1) + a*f[x]^3, Sqrt["s"]*c + 27*f[x]^y, x + ("T"^y*X)/f[a, b]^2, a*xa + g[y]^y + f[x]^2*g[y]^y}"#,
    r#"{2*I, 1/Sqrt[2], (a*c)/x^2, (2*"s")/X, 1 + I*Sqrt[x]*X^3, (2 - I/2) + xa^y/Sqrt[2], 1/8 + X^3 + f[a, b], 27/xa^2 + f[a, b], 1/2 + 2^(2 + y) + f[a, b]^2, (I^y*f[x]^3)/4 + (Sqrt[2]*f[a, b]^2)/x, 1/4 + g[y], ("T"*y)/Sqrt[2] + f[a, b] + g[y]/f[x]^2}"#,
    r#"{3 + 27*"s" + "T"^y, (-I)*"s"*Sqrt[a], 2*a, b^3, c, (2*I)*x + Sqrt[2]*X, c + 4*X^3, b - y^(-2), c^3*X + x^y*xa*y + ("T"*X^3)/f[a, b]^2, "s" + Sqrt[c] + I*f[a, b]^(1 + y), f[x] + Sqrt[3]*"T"*Sqrt[g[y]], x^(-2) + f[x]*g[y]^(2*y)}"#,
    r#"{-1, 8*X, "s"^2 + "T"^y*Sqrt[x]*xa^y, y^2, b + c*y, b^2 + X^y + 2^(y/2)*b^y*y^2, y^3*Sqrt[f[x]], (1 + I)*f[x]^2, 1/4 + 6*f[x], I + "T"^3/3 + "T"^2*f[x], 9 + y - g[y], xa/c^2 + 2^(1/4)*a*g[y]^3}"#,
    r#"{"s", 1/(2*Sqrt[2]) + Sqrt["T"]/4, 4*Sqrt[2]*b + b^y/a, -1 + Sqrt[3] + ("T"*x)/8, (a*Sqrt[y])/"s"^2, 3^y*a*f[x], 2*Sqrt[2] + f[x], y^y + (-1)^(1/4)*"T"^2*f[x] + "s"*b*f[a, b], -I + (2*b)/g[y], Sqrt[2] + ("s"*g[y]^2)/2^y, -x^2 + f[x] + "s"*g[y]^3, c + 27*c^3*g[y]^3 + g[y]^4/X}"#,
    r#"{-27, 1/3, 2^(-2 - y)*"s"^3, Sqrt["T"], 2 + (-1)^y*"T", Sqrt[2]*"s"^2*Sqrt[a], a + b^2 + a^2*X^3*xa, "T"^2 + a^y/y, I + y^y, (Sqrt["s"]*xa)/g[y]^2, 9/(x^2*f[a, b]) + x*f[x]^y*g[y], "s"/2 - I*X^(3/2) - "T"*g[y]^3}"#,
    r#"{17/2, Sqrt[2], "s"*Sqrt[c], y, -I + (3*X)/2 + "T"*xa*y, I*f[x]^3, c*f[x]^y, Sqrt[2] + f[x] + Sqrt[c]/f[a, b]^2, 4*I + (a^2*c)/9 + 1/(b*f[a, b]), f[a, b], (-1)^y*x^y*y^2 + 3^y*a*Sqrt[f[x]] + g[y]/2, 2^(1/4) + X + c^(3/2)*g[y]^3}"#,
    r#"{b^(-2), 3*I^y + 4*I^y*c, 3*c*xa, I + (-1)^(1/4)/3 + (3^y*y)/x^2, c^2 + b^2*f[x]^2 + c^3*f[x]^y, 4/"s"^2 + (3*Sqrt[f[x]])/2^y - xa^2/f[a, b], 1/4 + (I*Sqrt[f[a, b]])/xa, 2^(1/4)*xa^3 + a*xa^2*f[a, b], "s" - Sqrt[2]*x^y + f[a, b]^y, b*f[x]^y + Sqrt[2]*X*g[y]^y, b*x*X^y + xa^y*g[y]^y, -b + x^2*xa*f[a, b]^3 + Sqrt[xa]*f[a, b]^3*g[y]^y}"#,
    r#"{-I, "T"^3/4, 2 + "s"/a^2 + c^2/b, b^3 + x/2, a + (c*Sqrt[X])/xa^2, -I + "T"^(-1) + c/(a^2*f[x]), 2*c*Sqrt[X] + (Sqrt[2]*c^3)/f[x], xa^(-2) + Sqrt[f[a, b]], 3 + y^2*f[a, b], (I*Sqrt[X])/y^2 + 2*xa^y*f[x]^y - g[y], (3*Sqrt[y])/xa^2 + (y*f[a, b]^y)/2 + (a^y*g[y])/4, 3*Sqrt[2] + b^(-1) + "T"*Sqrt[xa]*g[y]}"#,
    r#"{2*Sqrt[2], xa, Sqrt[y], I/b + xa^(-1) + "s"^y*y^2, -9 + Sqrt[2] - xa*y^3, x + f[x], -(c^y/a^2) + I^y*"T"*X + 8*f[x], "T" + xa^(-1) - X^3*f[x]^y, xa*f[a, b]^(1 + y), 1 + Sqrt[y] + f[a, b], 3^y/8 + f[a, b]^y, f[x]^(-2) + g[y]/b + a*g[y]^3}"#,
    r#"{(-1)^(1/4)*Sqrt[2]*"s" + a, 8 + (3^y*a)/X, ("s"^y*X^2)/x, "T" + X/9 + X^3, (-I)*Sqrt[2] + xa, 1/("s"^2*c^2) + 4*b^y*xa^y, xa + y, b + xa^(-3/2) + f[x]^(-1), 2^y + c/("s"^2*a) + x^3*xa*f[x], Sqrt[2]*c + x^(-3) + f[a, b]/2, g[y]^(-2) + g[y]^(-1), Sqrt[f[x]] + f[a, b]^3*g[y]}"#,
    r#"{"s"^2/4, 2*Sqrt[2]*"T", "T"^3, X, -(a*X), c*X^3, 2 + (-1)^y + 2^(1/4)*xa, y^(-2), a^2 - xa^y + 2^(1/4)*Sqrt["T"]*f[x], 4 + f[a, b]^(-2), "s"/f[a, b], Sqrt[x]/2 + g[y]}"#,
    r#"{-2, b^(-2), 3 + b/(4*X^2), 1/Sqrt[2] + a^2*X^2, xa^y/X, 2^(-1 + y/2) + xa^2, Sqrt[c]*X*y^2, Sqrt[x] + x^y + a^3*X^2*y, Sqrt[x]/("s"*X^2) + f[x], b/2 + (2^(y/2)*Sqrt[X])/g[y], 1/(a^2*X^2) + "s"^y*y^3*g[y], ("s"^3*xa)/4 + (4*g[y]^3)/xa^2}"#,
    r#"{"s"^(-1), "T"^3, a^(-1) + 4*a^3, 8*a^3*c, Sqrt[2] + 2*Sqrt[2]*X^y, 3*y*Sqrt[f[x]], 2 + a^y + "s"*a^3*f[x], 3^y/2 + (b*f[a, b])/X, "s"^3*Sqrt["T"]*Sqrt[b] + X*f[a, b]^3, y + g[y], -4*X + 2^(y/2)*y^3 + (c^3*g[y])/x, Sqrt[3]*y + g[y]/(c*xa)}"#,
    r#"{Sqrt[2], y^3/"T"^2, xa^3 + (Sqrt[X]*y^y)/2^y, (c^2*x)/f[x]^2, x^3 + y/2 + f[x], 2*Sqrt[3]*X + 27*f[x] + a^3*y^3*f[x], "s"^(-2) + f[a, b]^(-2), 1 + Sqrt[f[x]] + 6*Sqrt[f[a, b]], "T"/xa^2 - c*f[a, b]^2, Sqrt["T"] - I/a^2 + f[a, b]^2/(2*f[x]), "T"^2 + c^3/(2*g[y]^2), c^3/2 + 1/(9*xa*g[y])}"#,
    r#"{9*Sqrt["T"] + Sqrt[2]/a, I^y + (2*a^2)/"s", 4*b, 8*x^3 + Sqrt[a]*Sqrt[c]*X, -"s"^y + b^2/y^2, y^(-1) + 1/(a^2*b*f[x]^2), (I*Sqrt[2])/x + y/f[x]^2, Sqrt[3]/c^3 + f[x], 4 + 8*c^y + f[x], 2/g[y]^2, a^3/3 - b/2 + g[y], (Sqrt[2]*a^2)/"s" + Sqrt[X] + (a*g[y]^y)/x}"#,
    r#"{-"s"^3, Sqrt[b]/a + Sqrt[c], 4 + "T"^3/(2*x^2), a^2 + (a^3*y)/2, 1/8 - b + xa^(2 + y)*y^y, Sqrt[c]*f[x]^2, f[x]/X^2 + f[x]^(-1 + y), 1/(b*X) + f[a, b]^(-2), X/"T"^2 + y*f[x]^5 + 1/(X^2*f[a, b]), Sqrt[2]*b^y*X^y + I/g[y]^2, -2*Sqrt[xa] + "s"*g[y], 2^(1 + y/2) + "T"^3/x^2 + ("s"*g[y]^3)/3}"#,
];

#[test]
fn sorts_as_mathematica() {
    let k = kernel(&[]);
    let wrong: Vec<String> = SORTED
        .iter()
        .filter(|list| {
            value(&k, &format!("OrderedQ[{list}]")) != "True"
                || value(&k, &format!("Sort[{list}]")) != value(&k, list)
        })
        .map(|list| {
            let sorted = value(&k, &format!("Sort[{list}]"));
            format!("{list}\n  sorted: {sorted}")
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    ("Sort[{c, a, b}]", "{a, b, c}"),
    ("Sort[f[c, a, b]]", "f[a, b, c]"),
    ("Sort[{}]", "{}"),
    ("Sort[f[]]", "f[]"),
    ("Sort[{b, \"a\", 2, f[a], a, 1.5}]", "{1.5, 2, \"a\", a, b, f[a]}"),
    ("Sort[<|a -> 2, b -> 1|>]", "<|b -> 1, a -> 2|>"),
    ("Sort[{3, 1, 2}, Order]", "{1, 2, 3}"),
    ("Sort[{b, a}, f]", "{b, a}"),
    ("Sort[{b, a, c}, p1]", "{b, a, c}"),
    ("Sort[{b, a, c}, m1]", "{c, a, b}"),
    ("Sort[{b, a, c}, p0]", "{b, a, c}"),
    ("Sort[{{1, b}, {0, c}, {1, a}}, lessEqual]", "{{0, c}, {1, b}, {1, a}}"),
    ("Sort[{{1, b}, {0, c}, {1, a}}, less]", "{{0, c}, {1, a}, {1, b}}"),
    ("OrderedQ[{a, b}]", "True"),
    ("OrderedQ[{b, a}]", "False"),
    ("OrderedQ[{x, x}]", "True"),
    ("OrderedQ[f[a, b]]", "True"),
    ("OrderedQ[{}]", "True"),
    ("OrderedQ[<|a -> 1, b -> 2|>]", "True"),
    ("OrderedQ[{b, a}, p1]", "True"),
    ("Order[x, y]", "1"),
    ("Order[y, x]", "-1"),
    ("Order[x, x]", "0"),
    ("Order[2 x, x]", "-1"),
    ("Order[1, 1.]", "1"),
];

/// Ordering functions: `p1`, `p0` and `m1` always give 1, 0 and -1;
/// `less` and `lessEqual` compare first elements (`Less` comes later).
const SETUP: &[&str] = &[
    "p1[_, _] := 1",
    "p0[_, _] := 0",
    "m1[_, _] := -1",
    "less[{i_, _}, {j_, _}] := MatchQ[Order[i, j], 1]",
    "lessEqual[{i_, _}, {j_, _}] := MatchQ[Order[i, j], 1 | 0]",
];

#[test]
fn as_in_mathematica() {
    let k = kernel(SETUP);
    for &(input, expected) in CASES {
        assert_eq!(value(&k, input), expected, "{input}");
    }
}

#[test]
fn bad_calls_fail() {
    let k = kernel(&[]);
    for (input, message) in [
        (
            "Sort[x]",
            "Sort::normal: Nonatomic expression expected at position 1 in Sort[x].",
        ),
        (
            "OrderedQ[x]",
            "OrderedQ::normal: Nonatomic expression expected at position 1 in OrderedQ[x].",
        ),
        (
            "Sort[]",
            "Sort::argt: Sort called with 0 arguments; 1 or 2 arguments are expected.",
        ),
        (
            "Order[x]",
            "Order::argr: Order called with 1 argument; 2 arguments are expected.",
        ),
    ] {
        assert_eq!(messages(&k, input), [message], "{input}");
    }
}
