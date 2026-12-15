// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use core::ops::ControlFlow;

use rtm_core::{Attribute, Attributes, Expr, ExprKind, SymbolId, system};
use rtm_lang::{Contexts, MAX_DEPTH, input_form, parse};
use rtm_num::{Number, Rational};

use crate::{Bindings, Host, NoEvaluation, Pattern, Template};

/// `e` with the atoms evaluation makes: `<|...|>`, `Rational[n, d]` and
/// `Complex[re, im]` written as calls become associations and numbers.
fn evaluated(e: &Expr) -> Expr {
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    let head = evaluated(head);
    let args: Vec<Expr> = args.iter().map(evaluated).collect();
    let numbers =
        || -> Option<Vec<Number>> { args.iter().map(|a| a.as_number().cloned()).collect() };
    if head.is_symbol(system::Association)
        && let Ok(a) = Expr::association(args.clone())
    {
        return a;
    }
    if head.is_symbol(system::Rational)
        && let Some([n, d]) = numbers().as_deref()
        && let (Some(n), Some(d)) = (n.as_integer(), d.as_integer())
    {
        return Rational::new(n.clone(), d.clone()).unwrap().into();
    }
    if head.is_symbol(system::Complex)
        && let Some([re, im]) = numbers().as_deref()
    {
        return Number::complex(re.clone(), im.clone()).unwrap().into();
    }
    Expr::normal(head, args)
}

fn expr(src: &str) -> Expr {
    evaluated(&parse(src, &Contexts::default()).unwrap())
}

fn pattern(src: &str) -> Pattern {
    Pattern::new(&expr(src)).unwrap_or_else(|e| panic!("{src}: {e}"))
}

fn name(short: &str) -> SymbolId {
    SymbolId::intern(&format!("Global`{short}")).unwrap()
}

fn print(e: &Expr) -> String {
    input_form(e, &Contexts::default()).to_string()
}

/// Matching without evaluation.
fn matches(p: &Pattern, e: &Expr) -> bool {
    let Ok(matches) = p.matches(e, &mut NoEvaluation);
    matches
}

/// A host with a tiny evaluator: enough of `IntegerQ`, `EvenQ`,
/// `Positive`, `Length`, comparisons of integers and `SameQ` for the
/// conditions and tests of [`CASES`]. It logs what it is asked, has the
/// `Default` values `Default[g1] = 0`, `Default[g2, 2] = two` and
/// `Default[g3, 2, 3] = twothree`, makes `o` `Orderless`, `fl` `Flat`
/// and `fo` both, gives `OneIdentity` to `dn`, to `di` and to `odi`,
/// `fdi` and `pdi`, which are also `Orderless`, `Flat` and both, with
/// `Default` values 0 for all but `dn`, and stops after `limit` steps.
#[derive(Default)]
struct Toy {
    log: Vec<String>,
    steps: u64,
    limit: Option<u64>,
}

/// Why [`Toy`] stopped.
#[derive(Debug, PartialEq, Eq)]
enum Stop {
    Limit,
    /// The condition `stop` was evaluated.
    Condition,
}

impl Host for Toy {
    type Error = Stop;

    fn condition(&mut self, test: &Template, bindings: &Bindings<'_>) -> Result<bool, Stop> {
        let test = test.instantiate(bindings);
        self.log.push(format!("condition {}", print(&test)));
        if test.is_symbol(name("stop")) {
            return Err(Stop::Condition);
        }
        Ok(evaluated_toy(&test).is_symbol(system::True))
    }

    fn test(&mut self, test: &Expr, e: &Expr) -> Result<bool, Stop> {
        let call = Expr::normal(test.clone(), [e.clone()]);
        self.log.push(format!("test {}", print(&call)));
        Ok(evaluated_toy(&call).is_symbol(system::True))
    }

    fn default_value(
        &mut self,
        head: SymbolId,
        position: usize,
        count: usize,
    ) -> Result<Option<Expr>, Stop> {
        let head_name = head.name();
        self.log
            .push(format!("default {} {position} {count}", head_name.short()));
        Ok(match (head_name.short(), position, count) {
            ("g1", _, _) => Some(Expr::from(0)),
            ("g2", 2, _) => Some(expr("two")),
            ("g3", 2, 3) => Some(expr("twothree")),
            ("di" | "odi" | "fdi" | "pdi", _, _) => Some(Expr::from(0)),
            _ => None,
        })
    }

    fn attributes(&mut self, head: SymbolId) -> Attributes {
        match head.name().short() {
            "o" => Attributes::of(&[Attribute::Orderless]),
            "fl" => Attributes::of(&[Attribute::Flat]),
            "fo" => Attributes::of(&[Attribute::Flat, Attribute::Orderless]),
            "dn" | "di" => Attributes::of(&[Attribute::OneIdentity]),
            "odi" => Attributes::of(&[Attribute::Orderless, Attribute::OneIdentity]),
            "fdi" => Attributes::of(&[Attribute::Flat, Attribute::OneIdentity]),
            "pdi" => Attributes::of(&[
                Attribute::Flat,
                Attribute::Orderless,
                Attribute::OneIdentity,
            ]),
            _ => Attributes::EMPTY,
        }
    }

    fn step(&mut self) -> Result<(), Stop> {
        self.steps += 1;
        match self.limit {
            Some(limit) if self.steps > limit => Err(Stop::Limit),
            _ => Ok(()),
        }
    }
}

/// The tiny evaluator of [`Toy`].
fn evaluated_toy(e: &Expr) -> Expr {
    let ExprKind::Normal { head, args } = e.kind() else {
        return e.clone();
    };
    let args: Vec<Expr> = args.iter().map(evaluated_toy).collect();
    let int = |a: &Expr| {
        a.as_number()
            .and_then(|n| n.as_integer())
            .and_then(|i| i.to_i64())
    };
    let truth = |v: bool| Expr::symbol(if v { system::True } else { system::False });
    let Some(h) = head.as_symbol() else {
        return Expr::normal(head.clone(), args);
    };
    let h = h.name();
    match (h.short(), &args[..]) {
        ("IntegerQ", [a]) => truth(int(a).is_some()),
        ("EvenQ", [a]) => truth(int(a).is_some_and(|i| i % 2 == 0)),
        ("Positive", [a]) if int(a).is_some() => truth(int(a).is_some_and(|i| i > 0)),
        ("Length", [a]) if a.has_head(system::List) => Expr::from(a.args().len() as i64),
        ("SameQ", [a, b]) => truth(a == b),
        (op, [a, b]) if int(a).is_some() && int(b).is_some() => {
            let (a, b) = (int(a).unwrap(), int(b).unwrap());
            match op {
                "Greater" => truth(a > b),
                "Less" => truth(a < b),
                "GreaterEqual" => truth(a >= b),
                "Equal" => truth(a == b),
                _ => Expr::normal(head.clone(), args.clone()),
            }
        }
        _ => Expr::normal(head.clone(), args.clone()),
    }
}

/// Every match of `p` against `e` with [`Toy`], written as Mathematica
/// writes `ReplaceList[e, p :> {{n1}, {n2}, ...}]` in `InputForm`, for the
/// names `names`.
fn replace_list(e: &str, p: &str, names: &str) -> String {
    let names: Vec<SymbolId> = names.split_whitespace().map(name).collect();
    let mut all = Vec::new();
    let flow = pattern(p).for_each_match(&expr(e), &mut Toy::default(), |b| {
        let values = names.iter().map(|&n| {
            let value = b.get(n).unwrap_or_default();
            Expr::normal(system::List, value.iter().cloned())
        });
        all.push(Expr::normal(system::List, values));
        ControlFlow::<()>::Continue(())
    });
    assert!(flow.unwrap().is_continue());
    print(&Expr::normal(system::List, all))
}

/// Expression, pattern, names, and Mathematica 15.0's
/// `ReplaceList[expr, pattern :> {{name1}, {name2}, ...}]` in `InputForm`,
/// with `Default[g1] = 0; Default[g2, 2] = two; Default[g3, 2, 3] = twothree`.
#[rustfmt::skip]
const CASES: &[(&str, &str, &str, &str)] = &[
    ("f[a, b, c]", "f[x__, y__]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}}"),
    ("f[a, b, c]", "f[x___, y___]", "x y", "{{{}, {a, b, c}}, {{a}, {b, c}}, {{a, b}, {c}}, {{a, b, c}, {}}}"),
    ("f[a, b, c]", "f[x___, b, y___]", "x y", "{{{a}, {c}}}"),
    ("f[a, b, c]", "f[__, x_, ___]", "x", "{{{b}}, {{c}}}"),
    ("f[a, b]", "f[x_, y_, z___]", "x y z", "{{{a}, {b}, {}}}"),
    ("f[a]", "f[x_, y_]", "x y", "{}"),
    ("f[]", "f[x___]", "x", "{{{}}}"),
    ("f[]", "f[]", "", "{{}}"),
    ("f[a]", "f[]", "", "{}"),
    ("f[a, 1, b, 2]", "f[___, x_Integer, ___]", "x", "{{{1}}, {{2}}}"),
    ("f[1, 2, b]", "f[x__Integer, y___]", "x y", "{{{1}, {2, b}}, {{1, 2}, {b}}}"),
    ("f[a, 1, 2]", "f[x__Integer, y___]", "x y", "{}"),
    ("f[g[a], h[b], g[c]]", "f[___, g[x_], ___]", "x", "{{{a}}, {{c}}}"),
    ("f[g[a, b], c]", "f[g[x__], y_]", "x y", "{{{a, b}, {c}}}"),
    ("f[a, b, c]", "f[_, _]", "", "{}"),
    ("f[a, b, c]", "f[a, _, c]", "", "{{}}"),
    ("f[a, b, c]", "f[a, __, d]", "", "{}"),
    ("f[a][b]", "_f", "", "{}"),
    ("f[a][b]", "_[_][_]", "", "{{}}"),
    ("f[a][b]", "h_[x_]", "h x", "{{{f[a]}, {b}}}"),
    ("f[a][b]", "_f[a]", "", "{}"),
    ("f[a]", "Blank[_]", "", "{}"),
    ("g[1][2]", "Blank[g[1]]", "", "{{}}"),
    ("x", "_Symbol", "", "{{}}"),
    ("Integer", "_Symbol", "", "{{}}"),
    ("\"s\"", "_String", "", "{{}}"),
    ("1", "_Integer", "", "{{}}"),
    ("1.5", "_Real", "", "{{}}"),
    ("f[a]", "_[]", "", "{}"),
    ("3", "_[___]", "", "{}"),
    ("\"s\"", "_[___]", "", "{}"),
    ("g[a, b][c, d]", "g[x__, ___][y__, ___]", "x y", "{{{a}, {c}}, {{a, b}, {c}}, {{a}, {c, d}}, {{a, b}, {c, d}}}"),
    ("f[g[a, b], g[c, d]]", "f[g[x__, ___], g[y__, ___]]", "x y", "{{{a}, {c}}, {{a}, {c, d}}, {{a, b}, {c}}, {{a, b}, {c, d}}}"),
    ("f[a][b, c]", "(x_ | f[x_])[y__, ___]", "x y", "{{{f[a]}, {b}}, {{a}, {b}}, {{f[a]}, {b, c}}, {{a}, {b, c}}}"),
    ("f[a, a]", "f[x_, x_]", "x", "{{{a}}}"),
    ("f[a, b]", "f[x_, x_]", "x", "{}"),
    ("f[a, b, a, b]", "f[x__, x__]", "x", "{{{a, b}}}"),
    ("f[a, b, a, b]", "f[x___, x___]", "x", "{{{a, b}}}"),
    ("f[a]", "f[x__, x__]", "x", "{}"),
    ("f[a, g[a]]", "f[x_, g[x_]]", "x", "{{{a}}}"),
    ("f[a, g[b]]", "f[x_, g[x_]]", "x", "{}"),
    ("f[1, 1.]", "f[x_, x_]", "x", "{}"),
    ("f[a, a]", "f[x_, x_Integer]", "x", "{}"),
    ("f[1, 1]", "f[x_, x_Integer]", "x", "{{{1}}}"),
    ("f[a, a]", "f[x : PatternSequence[_], x_]", "x", "{{{a}}}"),
    ("f[a, a]", "f[x : a, x_]", "x", "{{{a}}}"),
    ("f[a, b, c]", "f[(x__ | z_), y___]", "x z y", "{{{a}, {}, {b, c}}, {{}, {a}, {b, c}}, {{a, b}, {}, {c}}, {{a, b, c}, {}, {}}}"),
    ("f[a, b, c]", "f[x : (__ | z_), y___]", "x z y", "{{{a}, {}, {b, c}}, {{a}, {a}, {b, c}}, {{a, b}, {}, {c}}, {{a, b, c}, {}, {}}}"),
    ("f[a, b]", "f[(a | _), y___]", "y", "{{{b}}}"),
    ("f[a, b]", "f[(_ | a), y___]", "y", "{{{b}}}"),
    ("f[a, b]", "f[(x_ | _), y___]", "x y", "{{{a}, {b}}, {{}, {b}}}"),
    ("f[a, b, c]", "f[(PatternSequence[__, __] | z), y___]", "y", "{{{c}}, {{}}, {{}}}"),
    ("f[a, b, c]", "f[x : (__ | PatternSequence[_]), y___]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}, {{a, b, c}, {}}}"),
    ("f[a, b]", "f[x : (PatternSequence[_, _] | _), y___]", "x y", "{{{a}, {b}}, {{a, b}, {}}}"),
    ("f[a]", "f[y_ | y_]", "y", "{{{a}}, {{a}}}"),
    ("a", "y_ | z_", "y z", "{{{a}, {}}, {{}, {a}}}"),
    ("f[a, b, c]", "f[x__, PatternSequence[y_, z_] | w_]", "x y z w", "{{{a}, {b}, {c}, {}}, {{a, b}, {}, {}, {c}}}"),
    ("f[a, b, c]", "f[(PatternSequence[x__, __] | PatternSequence[__, __]), y___]", "x y", "{{{a}, {c}}, {{}, {c}}, {{a}, {}}, {{a, b}, {}}, {{}, {}}, {{}, {}}}"),
    ("f[a]", "f[Alternatives[]]", "", "{}"),
    ("f[a, b]", "f[x__ | (y_ | z__)]", "x y z", "{{{a, b}, {}, {}}, {{}, {}, {a, b}}}"),
    ("f[a, b, c]", "f[PatternSequence[x__, y___], z___]", "x y z", "{{{a}, {}, {b, c}}, {{a}, {b}, {c}}, {{a, b}, {}, {c}}, {{a}, {b, c}, {}}, {{a, b}, {c}, {}}, {{a, b, c}, {}, {}}}"),
    ("f[a, b, c]", "f[PatternSequence[__, __], y___]", "y", "{{{c}}, {{}}, {{}}}"),
    ("f[a, b, c]", "f[PatternSequence[x_, y_], z_]", "x y z", "{{{a}, {b}, {c}}}"),
    ("f[a]", "f[PatternSequence[]]", "", "{}"),
    ("f[]", "f[PatternSequence[]]", "", "{{}}"),
    ("f[a, b]", "f[x : PatternSequence[_, _]]", "x", "{{{a, b}}}"),
    ("f[a, b, c]", "f[x : PatternSequence[_, y__]]", "x y", "{{{a, b, c}, {b, c}}}"),
    ("f[a, b, c]", "f[PatternSequence[x_, PatternSequence[y_, z_]]]", "x y z", "{{{a}, {b}, {c}}}"),
    ("a", "PatternSequence[x_]", "x", "{{{a}}}"),
    ("f[a, b, c]", "f[___, x : Except[b], ___]", "x", "{{{a}}, {{c}}}"),
    ("f[1, a, 2]", "f[___, x : Except[1, _Integer], ___]", "x", "{{{2}}}"),
    ("f[a]", "f[Except[b, x_ : 1]]", "x", "{{{a}}}"),
    ("f[a, b]", "f[Except[c]]", "", "{}"),
    ("f[]", "f[Except[c]]", "", "{}"),
    ("f[1]", "f[Except[x_String, y_]]", "x y", "{{{}, {1}}}"),
    ("f[a]", "f[Except[b, Except[c, _]]]", "", "{{}}"),
    ("f[a, a]", "f[x_, Except[x_]]", "x", "{}"),
    ("f[a, b]", "f[x_, Except[x_]]", "x", "{{{a}}}"),
    ("f[a, b]", "f[Except[a], y___]", "y", "{}"),
    ("x_", "Verbatim[x_]", "", "{{}}"),
    ("a", "Verbatim[x_]", "", "{}"),
    ("f[x_]", "f[Verbatim[x_]]", "", "{{}}"),
    ("f[a]", "HoldPattern[f[x_]]", "x", "{{{a}}}"),
    ("f[a, b]", "Verbatim[f][x__]", "x", "{{{a, b}}}"),
    ("f[a, b]", "Verbatim[_][x__]", "x", "{}"),
    ("<|a -> 1|>", "<|a -> x_|>", "x", "{{{1}}}"),
    ("<|a -> 1, b -> 2|>", "<|b -> _, a -> _|>", "", "{}"),
    ("<|a -> 1, b -> 2|>", "Association[x__]", "x", "{{{a -> 1, b -> 2}}}"),
    ("<|a :> 1|>", "<|a -> _|>", "", "{}"),
    ("<||>", "_[]", "", "{{}}"),
    ("<||>", "Association[]", "", "{{}}"),
    ("<|a -> 1|>", "_Association", "", "{{}}"),
    ("<|a -> 1, b -> 2|>", "h_[___, k_ -> 2, ___]", "h k", "{{{Association}, {b}}}"),
    ("Rational[1, 2]", "_[_, _]", "", "{{}}"),
    ("Rational[1, 2]", "h_[x__]", "h x", "{{{Rational}, {1, 2}}}"),
    ("Rational[1, 2]", "Rational[x_, 2]", "x", "{{{1}}}"),
    ("Rational[1, 2]", "_Rational", "", "{{}}"),
    ("Rational[1, 2]", "f[x_, y_]", "x y", "{}"),
    ("Complex[2, 3]", "h_[x_, y_]", "h x y", "{{{Complex}, {2}, {3}}}"),
    ("Complex[2, 3]", "_Complex", "", "{{}}"),
    ("Complex[1.5, 2.5]", "Complex[x_Real, _]", "x", "{{{1.5}}}"),
    ("3", "Rational[_, _]", "", "{}"),
    // Conditions, pattern tests and defaults (Phase 2 step 4c).
    ("f[2, 1]", "f[x_ /; x > 1, y_]", "x y", "{{{2}, {1}}}"),
    ("f[1, 2]", "f[x_ /; x > 1, y_]", "x y", "{}"),
    ("f[1, 2, 3]", "f[x__ /; Length[{x}] >= 2, y___]", "x y", "{{{1, 2}, {3}}, {{1, 2, 3}, {}}}"),
    ("f[1]", "f[x_ /; 1]", "x", "{}"),
    ("f[1]", "f[x_ /; foo]", "x", "{}"),
    ("f[1]", "f[_ /; True]", "", "{{}}"),
    ("f[1, 2]", "f[x_ /; x < y, y_]", "x y", "{}"),
    ("f[1, 2]", "f[x_, y_] /; x < y", "x y", "{{{1}, {2}}}"),
    ("f[2, 1]", "f[x_, y_] /; x < y", "x y", "{}"),
    ("f[1, 2, 3]", "f[x_, y__] /; Length[{y}] == 2", "x y", "{{{1}, {2, 3}}}"),
    ("f[1, 2, 3, 4]", "f[x__, y__] /; Length[{x}] > Length[{y}]", "x y", "{{{1, 2, 3}, {4}}}"),
    ("f[1, 2, a, 3]", "f[x__?IntegerQ, y___]", "x y", "{{{1}, {2, a, 3}}, {{1, 2}, {a, 3}}}"),
    ("f[1, 2, a]", "f[___, x_?IntegerQ, ___]", "x", "{{{1}}, {{2}}}"),
    ("f[1, 2]", "f[PatternSequence[_, _]?IntegerQ]", "", "{{}}"),
    ("f[1, a]", "f[PatternSequence[_, _]?IntegerQ]", "", "{}"),
    ("f[]", "f[___?IntegerQ]", "", "{{}}"),
    ("f[1, -2, 3]", "f[___, x_Integer?Positive, ___]", "x", "{{{1}}, {{3}}}"),
    ("f[1, 2]", "f[x_?EvenQ, y_]", "x y", "{}"),
    ("f[1, 2, 4]", "f[x_, (y_?EvenQ) /; y > x, z___]", "x y z", "{}"),
    ("f[1, 2]", "f[x_, y_ /; x === y]", "x y", "{}"),
    ("f[2, 2]", "f[x_, y_ /; x === y]", "x y", "{}"),
    ("f[a]", "f[x_ : 1, y___]", "x y", "{{{a}, {}}, {{1}, {a}}}"),
    ("f[a, b]", "f[x_ : 1, y_ : 2, z___]", "x y z", "{{{a}, {b}, {}}, {{a}, {2}, {b}}, {{1}, {a}, {b}}, {{1}, {2}, {a, b}}}"),
    ("f[a]", "f[x___, y_ : 2]", "x y", "{{{}, {a}}, {{a}, {2}}}"),
    ("f[3]", "f[x_ : 0, y_] /; x < y", "x y", "{{{0}, {3}}}"),
    ("f[]", "f[x_Integer : a]", "x", "{{{a}}}"),
    ("f[]", "f[Optional[g[x_], g[5]]]", "x", "{{{5}}}"),
    ("f[]", "f[Optional[g[x_], h[5]]]", "x", "{}"),
    ("f[]", "f[Optional[g[x_, y_], g[5]]]", "x y", "{}"),
    ("f[]", "f[Optional[x_?IntegerQ, a]]", "x", "{{{a}}}"),
    ("f[]", "f[Optional[x : g[_], a]]", "x", "{{{a}}}"),
    ("f[]", "f[Optional[x : g[_Integer], g[a]]]", "x", "{{{g[a]}}}"),
    ("f[]", "f[Optional[g[x_Integer], g[a]]]", "x", "{}"),
    ("f[]", "f[Optional[g[x_ /; x > 5], g[1]]]", "x", "{{{1}}}"),
    ("f[]", "f[Optional[_, a]]", "", "{{}}"),
    ("f[]", "f[Optional[x_ | y_, a]]", "x y", "{{{a}, {}}}"),
    ("f[]", "f[Optional[a, a]]", "", "{{}}"),
    ("f[]", "f[Optional[b, a]]", "", "{}"),
    ("f[a, b]", "f[Optional[x__, d], y___]", "x y", "{{{a}, {b}}, {{a, b}, {}}, {{d}, {a, b}}}"),
    ("f[]", "f[Optional[g[x_]?(False &), g[1]]]", "x", "{{{1}}}"),
    ("f[]", "f[Optional[x_ /; x > 5, 1]]", "x", "{{{1}}}"),
    ("f[]", "f[Optional[x_, 1] | y_]", "x y", "{}"),
    ("f[a]", "f[Optional[x_, 1] | y_]", "x y", "{{{a}, {}}, {{}, {a}}}"),
    ("a", "Optional[x_, 1]", "x", "{{{a}}}"),
    ("f[]", "f[PatternSequence[Optional[x_, 1]]]", "x", "{{{1}}}"),
    ("f[]", "f[Except[b, Optional[x_, 1]]]", "x", "{}"),
    ("f[g[]]", "f[g[Optional[x_, 1]]]", "x", "{{{1}}}"),
    ("f[]", "f[HoldPattern[Optional[x_, 1]]]", "x", "{{{1}}}"),
    ("f[a]", "f[Optional[x_, 1]] /; True", "x", "{{{a}}}"),
    ("f[]", "f[Optional[x_, 1]] /; True", "x", "{{{1}}}"),
    ("f[]", "f[Optional[x_, 1], Optional[y_, x]]", "x y", "{{{1}, {x}}}"),
    ("f[a]", "f[Optional[x_, 1], Optional[x_, 1]]", "x", "{}"),
    ("f[a]", "f[Optional[x_, a], Optional[x_, 1]]", "x", "{{{a}}}"),
    ("f[a]", "f[Except[b, x_ : 1]]", "x", "{{{a}}}"),
    ("g1[]", "g1[x_., y_.]", "x y", "{{{0}, {0}}}"),
    ("g1[a]", "g1[x_., y_.]", "x y", "{{{a}, {0}}, {{0}, {a}}}"),
    ("g2[]", "g2[x_., y_.]", "x y", "{}"),
    ("g2[a]", "g2[x_, y_.]", "x y", "{{{a}, {two}}}"),
    ("g3[a]", "g3[x_, y_., z_.]", "x y z", "{}"),
    ("g3[a, b]", "g3[x_, y_., z_]", "x y z", "{{{a}, {twothree}, {b}}}"),
    ("g1[]", "g1[PatternSequence[x_.]]", "x", "{{{0}}}"),
    ("g1[]", "_[x_.]", "x", "{}"),
    ("g1[]", "HoldPattern[g1][x_.]", "x", "{{{0}}}"),
    ("f[]", "f[x_.]", "x", "{}"),
    // Repeats, Longest and Shortest (Phase 2 step 4d).
    ("f[a, a, a, b]", "f[x : a .., y___]", "x y", "{{{a}, {a, a, b}}, {{a, a}, {a, b}}, {{a, a, a}, {b}}}"),
    ("f[a, a, a]", "f[x : a ..., y___]", "x y", "{{{}, {a, a, a}}, {{a}, {a, a}}, {{a, a}, {a}}, {{a, a, a}, {}}}"),
    ("f[a, b, c, d]", "f[(__) ..]", "", "{{}}"),
    ("f[a, b, c]", "f[x : (y__ ..)]", "x y", "{{{a, b, c}, {a, b, c}}}"),
    ("f[a, b, a, b]", "f[x : (y__ ..)]", "x y", "{{{a, b, a, b}, {a, b}}, {{a, b, a, b}, {a, b, a, b}}}"),
    ("f[a, b, c]", "f[(PatternSequence[u_, v___]) ..]", "u v", "{{{a}, {b, c}}}"),
    ("f[a, b, c, d]", "f[(x__) .., y___]", "x y", "{{{a}, {b, c, d}}, {{a, b}, {c, d}}, {{a, b, c}, {d}}, {{a, b, c, d}, {}}}"),
    ("{a, b}", "{(x_ | y_) ..}", "x y", "{{{a}, {b}}, {{b}, {a}}}"),
    ("a", "a ..", "", "{{}}"),
    ("a", "Repeated[a, {2}]", "", "{}"),
    ("a", "Repeated[a, {0, 1}]", "", "{{}}"),
    ("f[]", "f[(___) ..]", "", "{{}}"),
    ("f[a, b]", "f[x : (___ ..)]", "x", "{{{a, b}}}"),
    ("f[a, b]", "f[x : (PatternSequence[] ..)]", "x", "{}"),
    ("f[]", "f[x : (PatternSequence[] ...)]", "x", "{{{}}}"),
    ("f[]", "f[x : (PatternSequence[] ..)]", "x", "{{{}}}"),
    ("f[]", "f[a ..]", "", "{}"),
    ("f[]", "f[a ...]", "", "{{}}"),
    ("f[a, b, c]", "f[Longest[x__], y__]", "x y", "{{{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[x__, Longest[y__]]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}}"),
    ("f[a, b, c]", "f[Shortest[x___], y___]", "x y", "{{{}, {a, b, c}}, {{a}, {b, c}}, {{a, b}, {c}}, {{a, b, c}, {}}}"),
    ("f[a, b, c]", "f[Longest[x___], Longest[y___]]", "x y", "{{{a, b, c}, {}}, {{a, b}, {c}}, {{a}, {b, c}}, {{}, {a, b, c}}}"),
    ("f[a]", "f[Shortest[x_ : 1], y___]", "x y", "{{{1}, {a}}, {{a}, {}}}"),
    ("f[a]", "f[Longest[x_ : 1], y___]", "x y", "{{{a}, {}}, {{1}, {a}}}"),
    ("f[a, a, b]", "f[Longest[x : a ..], y___]", "x y", "{{{a, a}, {b}}, {{a}, {a, b}}}"),
    ("f[a, a, a]", "f[x : Repeated[a, {1, 2}], y___]", "x y", "{{{a}, {a, a}}, {{a, a}, {a}}}"),
    ("f[a, b, c, d]", "f[x : Repeated[_, {2, 3}], y___]", "x y", "{{{a, b}, {c, d}}, {{a, b, c}, {d}}}"),
    ("f[a, b, c]", "f[Longest[x : PatternSequence[_, ___]], y___]", "x y", "{{{a, b, c}, {}}, {{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[PatternSequence[Longest[x__], y__], z___]", "x y z", "{{{a}, {b}, {c}}, {{a, b}, {c}, {}}, {{a}, {b, c}, {}}}"),
    ("f[a, b, c]", "Longest[f[x__, y__]]", "x y", "{{{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[x__ | Longest[y__], z___]", "x y z", "{{{a, b, c}, {}, {}}, {{}, {a, b, c}, {}}, {{a, b}, {}, {c}}, {{}, {a, b}, {c}}, {{a}, {}, {b, c}}, {{}, {a}, {b, c}}}"),
    ("f[a, b, c]", "f[Longest[x__ | y__], z___]", "x y z", "{{{a, b, c}, {}, {}}, {{}, {a, b, c}, {}}, {{a, b}, {}, {c}}, {{}, {a, b}, {c}}, {{a}, {}, {b, c}}, {{}, {a}, {b, c}}}"),
    ("f[a, b, c]", "f[(PatternSequence[__, __]) ..]", "", "{{}, {}}"),
    ("f[a, a, a]", "f[(PatternSequence[a, x___]) ..]", "x", "{{{}}, {{a, a}}}"),
    ("f[a, b, c]", "f[x : Longest[y__], z___]", "y z", "{{{a, b, c}, {}}, {{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[Longest[y__] /; True, z___]", "y z", "{{{a, b, c}, {}}, {{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[(Longest[__]) .., y___]", "y", "{{{}}, {{c}}, {{b, c}}}"),
    ("f[]", "f[x : Repeated[___, {3}]]", "x", "{{{}}}"),
    ("f[a]", "f[x : (a | PatternSequence[]) .., y___]", "x y", "{{{}, {a}}, {{a}, {}}}"),
    ("f[a, a, b]", "f[x : (a | PatternSequence[]) .., y___]", "x y", "{{{}, {a, a, b}}, {{a}, {a, b}}, {{a, a}, {b}}}"),
    ("f[a, b]", "f[x : (_ ...), y : (_ ...)]", "x y", "{{{}, {a, b}}, {{a}, {b}}, {{a, b}, {}}}"),
    ("f[a, a, a]", "f[x : (a ..), x : (a ..), y___]", "x y", "{{{a}, {a}}}"),
    ("f[a, b, c]", "f[Shortest[x__], Longest[y__], z___]", "x y z", "{{{a}, {b, c}, {}}, {{a}, {b}, {c}}, {{a, b}, {c}, {}}}"),
    ("f[a, b, c]", "f[Longest[x__], Longest[y___]]", "x y", "{{{a, b, c}, {}}, {{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[1, 2, 3]", "f[(x_ /; x < 3) .., y___]", "x y", "{{{1}, {2, 3}}}"),
    ("f[1, 2, 3]", "f[(_?IntegerQ) .., y___]", "y", "{{{2, 3}}, {{3}}, {{}}}"),
    ("f[g[1], g[2], h[3]]", "f[(g[_]) .., y___]", "y", "{{{g[2], h[3]}}, {{h[3]}}}"),
    ("f[a, b, a, b, a, b]", "f[x : (PatternSequence[a, b] ..)]", "x", "{{{a, b, a, b, a, b}}}"),
    ("f[a, b, a, b, a, b]", "f[Repeated[PatternSequence[a, b], {2}], y___]", "y", "{{{a, b}}}"),
    ("f[1, 2, a]", "f[x : (_Integer ..), y___]", "x y", "{{{1}, {2, a}}, {{1, 2}, {a}}}"),
    ("f[a, a, a]", "f[x_ .., y___]", "x y", "{{{a}, {a, a}}, {{a}, {a}}, {{a}, {}}}"),
    ("f[a, b, a]", "f[x_ .., y___]", "x y", "{{{a}, {b, a}}}"),
    ("f[a, b, b]", "f[(x_ | y_) .., z___]", "x y z", "{{{a}, {}, {b, b}}, {{}, {a}, {b, b}}, {{a}, {b}, {b}}, {{b}, {a}, {b}}, {{a}, {b}, {}}, {{b}, {a}, {}}}"),
    ("f[a, b, c]", "f[x : Repeated[_, {0, 1}], y___]", "x y", "{{{}, {a, b, c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[x : RepeatedNull[_, 2], y___]", "x y", "{{{}, {a, b, c}}, {{a}, {b, c}}, {{a, b}, {c}}}"),
    ("f[a, b, c]", "f[x : Repeated[_, 2], y___]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}}"),
    ("f[a, b, c]", "f[x : Repeated[_, {0}], y___]", "x y", "{{{}, {a, b, c}}}"),
    ("f[g[a, a], g[b]]", "f[g[x : a ..], g[y : b ..]]", "x y", "{{{a, a}, {b}}}"),
    ("f[a, b]", "f[x : Longest[(_ | __) ..]]", "x", "{{{a, b}}}"),
    ("f[a, b, c]", "f[Shortest[x : (_ ..)], y___]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}, {{a, b, c}, {}}}"),
    ("f[a, b, c]", "f[Longest[x : (_ ...)], y___]", "x y", "{{{a, b, c}, {}}, {{a, b}, {c}}, {{a}, {b, c}}, {{}, {a, b, c}}}"),
    ("f[a, b, c, d]", "Longest[f[x__, y__, z___]]", "x y z", "{{{a, b, c}, {d}, {}}, {{a, b}, {c, d}, {}}, {{a, b}, {c}, {d}}, {{a}, {b, c, d}, {}}, {{a}, {b, c}, {d}}, {{a}, {b}, {c, d}}}"),
    ("f[g[a, b, c]]", "f[Longest[g[x__, y__]]]", "x y", "{{{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c, d]", "f[Longest[PatternSequence[x__, y__]], z___]", "x y z", "{{{a, b, c}, {d}, {}}, {{a, b}, {c, d}, {}}, {{a}, {b, c, d}, {}}, {{a, b}, {c}, {d}}, {{a}, {b, c}, {d}}, {{a}, {b}, {c, d}}}"),
    ("f[a, b, c]", "Shortest[f[Longest[x__], y__]]", "x y", "{{{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "Longest[f[Shortest[x__], y__]]", "x y", "{{{a}, {b, c}}, {{a, b}, {c}}}"),
    ("f[g[a, b, c], h[a, b]]", "Longest[f[g[x__, ___], h[y__, ___]]]", "x y", "{{{a, b, c}, {a, b}}, {{a, b, c}, {a}}, {{a, b}, {a, b}}, {{a, b}, {a}}, {{a}, {a, b}}, {{a}, {a}}}"),
    ("f[g[a, b, c]]", "f[x : Longest[g[y__, z__]]]", "y z", "{{{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c]", "f[Longest[x__ /; True], y__]", "x y", "{{{a, b}, {c}}, {{a}, {b, c}}}"),
    ("f[a, b, c, d]", "f[Longest[x : (PatternSequence[_, _] | _) ..], y___]", "x y", "{{{a, b, c, d}, {}}, {{a, b, c}, {d}}, {{a, b}, {c, d}}, {{a}, {b, c, d}}}"),
    ("f[a, b, c, d]", "f[x : Longest[PatternSequence[_, u___]], y___]", "x u y", "{{{a, b, c, d}, {b, c, d}, {}}, {{a, b, c}, {b, c}, {d}}, {{a, b}, {b}, {c, d}}, {{a}, {}, {b, c, d}}}"),
    ("f[a, b, a, b]", "Longest[f[x : (y__ ..)]]", "x y", "{{{a, b, a, b}, {a, b, a, b}}, {{a, b, a, b}, {a, b}}}"),
    ("f[a, b, a, b]", "f[Longest[x : (y__ ..)]]", "x y", "{{{a, b, a, b}, {a, b, a, b}}, {{a, b, a, b}, {a, b}}}"),
    ("f[a, b, a, b]", "f[x : (Longest[y__] ..)]", "x y", "{{{a, b, a, b}, {a, b, a, b}}, {{a, b, a, b}, {a, b}}}"),
    ("f[a, a, a, a]", "Longest[f[(PatternSequence[a, u___]) ..]]", "u", "{{{a, a, a}}, {{a}}, {{}}}"),
    ("f[a, a, a, a]", "f[(PatternSequence[a, u___]) ..]", "u", "{{{}}, {{a}}, {{a, a, a}}}"),
    ("f[a, a, a, a]", "f[Longest[(PatternSequence[a, u___]) ..]]", "u", "{{{a, a, a}}, {{a}}, {{}}}"),
    ("f[a]", "Longest[f[x_ : 1, y___]]", "x y", "{{{a}, {}}, {{1}, {a}}}"),
    ("f[a]", "Shortest[f[x_ : 1, y___]]", "x y", "{{{1}, {a}}, {{a}, {}}}"),
    ("f[a, b]", "f[a | Longest[__], y___]", "y", "{{{}}, {{b}}}"),
    ("f[a, b, c]", "f[Longest[x__], Shortest[y__], z___]", "x y z", "{{{a, b}, {c}, {}}, {{a}, {b}, {c}}, {{a}, {b, c}, {}}}"),
];

/// As [`CASES`], with `SetAttributes[o, Orderless]`: expressions and
/// patterns are written as evaluation leaves them, their arguments sorted.
#[rustfmt::skip]
const ORDERLESS: &[(&str, &str, &str, &str)] = &[
    ("o[a, b, c]", "o[x_, y__]", "x y", "{{{a}, {b, c}}, {{b}, {a, c}}, {{c}, {a, b}}}"),
    ("o[a, b, c]", "o[x__, y__]", "x y", "{{{a}, {b, c}}, {{b}, {a, c}}, {{c}, {a, b}}, {{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}}"),
    ("o[a, b, c]", "o[x___, y___]", "x y", "{{{}, {a, b, c}}, {{a}, {b, c}}, {{b}, {a, c}}, {{c}, {a, b}}, {{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}, {{a, b, c}, {}}}"),
    ("o[a, b]", "o[x_, x_]", "x", "{}"),
    ("o[a, a, b]", "o[x_, x_, y_]", "x y", "{{{a}, {b}}, {{a}, {b}}}"),
    ("o[a, b, c]", "o[b, x__]", "x", "{{{a, c}}}"),
    ("o[1, 2, a]", "o[x_Integer, y__]", "x y", "{{{1}, {2, a}}, {{2}, {1, a}}}"),
    ("o[a, b, c]", "o[Longest[x__], y__]", "x y", "{{{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}, {{a}, {b, c}}, {{b}, {a, c}}, {{c}, {a, b}}}"),
    ("o[a, b]", "o[y_ : 0, x_, z___]", "x y z", "{{{b}, {a}, {}}, {{a}, {b}, {}}, {{a}, {0}, {b}}, {{b}, {0}, {a}}}"),
    ("o[a, b, c]", "o[x : (_ ..), y_]", "x y", "{{{b, c}, {a}}, {{a, c}, {b}}, {{a, b}, {c}}}"),
    ("o[a, b, c]", "o[z_, PatternSequence[x_, y_]]", "x y z", "{{{b}, {c}, {a}}, {{c}, {b}, {a}}, {{a}, {c}, {b}}, {{c}, {a}, {b}}, {{a}, {b}, {c}}, {{b}, {a}, {c}}}"),
    ("o[a, b, c, d]", "o[x_, y_, z__]", "x y z", "{{{a}, {b}, {c, d}}, {{a}, {c}, {b, d}}, {{a}, {d}, {b, c}}, {{b}, {a}, {c, d}}, {{b}, {c}, {a, d}}, {{b}, {d}, {a, c}}, {{c}, {a}, {b, d}}, {{c}, {b}, {a, d}}, {{c}, {d}, {a, b}}, {{d}, {a}, {b, c}}, {{d}, {b}, {a, c}}, {{d}, {c}, {a, b}}}"),
    ("o[g[1], g[2], h[3]]", "o[g[x_], y__]", "x y", "{{{1}, {g[2], h[3]}}, {{2}, {g[1], h[3]}}}"),
    ("o[a, b, c]", "o[x_ | g[x_], y__]", "x y", "{{{a}, {b, c}}, {{b}, {a, c}}, {{c}, {a, b}}}"),
    ("o[a, b, c]", "o[x__ /; Length[{x}] == 2, y_]", "x y", "{{{b, c}, {a}}, {{a, c}, {b}}, {{a, b}, {c}}}"),
    ("g[o[a, b], o[b, c]]", "g[o[x_, y_], o[y_, z_]]", "x y z", "{{{a}, {b}, {c}}}"),
    ("o[a, b, c]", "o[x__, y_]", "x y", "{{{b, c}, {a}}, {{a, c}, {b}}, {{a, b}, {c}}}"),
    ("o[a, b, c, d]", "o[x__, y_, z__]", "x y z", "{{{b}, {a}, {c, d}}, {{c}, {a}, {b, d}}, {{d}, {a}, {b, c}}, {{a}, {b}, {c, d}}, {{c}, {b}, {a, d}}, {{d}, {b}, {a, c}}, {{a}, {c}, {b, d}}, {{b}, {c}, {a, d}}, {{d}, {c}, {a, b}}, {{a}, {d}, {b, c}}, {{b}, {d}, {a, c}}, {{c}, {d}, {a, b}}, {{b, c}, {a}, {d}}, {{b, d}, {a}, {c}}, {{c, d}, {a}, {b}}, {{a, c}, {b}, {d}}, {{a, d}, {b}, {c}}, {{c, d}, {b}, {a}}, {{a, b}, {c}, {d}}, {{a, d}, {c}, {b}}, {{b, d}, {c}, {a}}, {{a, b}, {d}, {c}}, {{a, c}, {d}, {b}}, {{b, c}, {d}, {a}}}"),
    ("o[a, b, c]", "o[y_ : 0, x___]", "x y", "{{{b, c}, {a}}, {{a, c}, {b}}, {{a, b}, {c}}, {{a, b, c}, {0}}}"),
    ("o[a, b, c, d]", "o[x__, y__, z_]", "x y z", "{{{b}, {c, d}, {a}}, {{c}, {b, d}, {a}}, {{d}, {b, c}, {a}}, {{a}, {c, d}, {b}}, {{c}, {a, d}, {b}}, {{d}, {a, c}, {b}}, {{a}, {b, d}, {c}}, {{b}, {a, d}, {c}}, {{d}, {a, b}, {c}}, {{a}, {b, c}, {d}}, {{b}, {a, c}, {d}}, {{c}, {a, b}, {d}}, {{b, c}, {d}, {a}}, {{b, d}, {c}, {a}}, {{c, d}, {b}, {a}}, {{a, c}, {d}, {b}}, {{a, d}, {c}, {b}}, {{c, d}, {a}, {b}}, {{a, b}, {d}, {c}}, {{a, d}, {b}, {c}}, {{b, d}, {a}, {c}}, {{a, b}, {c}, {d}}, {{a, c}, {b}, {d}}, {{b, c}, {a}, {d}}}"),
    ("o[a, g[1], g[2]]", "o[g[y_], x__]", "x y", "{{{a, g[2]}, {1}}, {{a, g[1]}, {2}}}"),
    ("o[a, b, c]", "o[Except[a], x__]", "x", "{{{a, c}}, {{a, b}}}"),
    ("o[a, b, c]", "o[x__, y : (_ | PatternSequence[])]", "x y", "{{{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}, {{a, b, c}, {}}}"),
    ("o[a, b, c]", "o[x__, PatternSequence[y_]]", "x y", "{{{b, c}, {a}}, {{a, c}, {b}}, {{a, b}, {c}}}"),
    ("o[a, b, c]", "o[x__, PatternSequence[y_, z_]]", "x y z", "{{{a}, {b}, {c}}, {{a}, {c}, {b}}, {{b}, {a}, {c}}, {{b}, {c}, {a}}, {{c}, {a}, {b}}, {{c}, {b}, {a}}}"),
    ("o[a, b, c]", "o[x__, y_ ..]", "x y", "{{{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}}"),
    // A head that is not a literal symbol does not take its attributes.
    ("o[a, b]", "h_[x_, y_]", "h x y", "{{{o}, {a}, {b}}}"),
];

/// As [`CASES`], for `Flat` heads: `fl` is `Flat` and `fo` is `Flat` and
/// `Orderless`. With or without `OneIdentity`, they match as Mathematica
/// matches heads that also have `OneIdentity` (RFC 0002, deviation 17), so
/// the expected values are Mathematica's for such heads (`fi`, `foi`),
/// renamed.
#[rustfmt::skip]
const FLAT: &[(&str, &str, &str, &str)] = &[
    ("fl[a, b, c]", "fl[x_, y_]", "x y", "{{{a}, {fl[b, c]}}, {{fl[a, b]}, {c}}}"),
    ("fl[a, b]", "fl[x_]", "x", "{{{fl[a, b]}}}"),
    ("fl[a]", "fl[x_]", "x", "{{{a}}}"),
    ("fl[a, b, c]", "HoldPattern[fl[fl[x_, y_], z_]]", "x y z", "{}"),
    ("fl[a, b, c]", "fl[Except[a], y_]", "y", "{}"),
    ("fl[a, b, c]", "fl[Except[c, w_], y_]", "w y", "{{{a}, {fl[b, c]}}, {{fl[a, b]}, {c}}}"),
    ("fl[a, a, a]", "fl[x_ ..]", "x", "{{{a}}}"),
    ("fl[a, b, c]", "fl[x : (_ ..)]", "x", "{{{a, b, c}}}"),
    ("fl[a, b, c]", "fl[(x : _) .., y_]", "x y", "{{{a}, {fl[b, c]}}}"),
    ("fl[a, b, c, d]", "fl[PatternSequence[x_, y_], z_]", "x y z", "{{{a}, {b}, {fl[c, d]}}}"),
    ("fl[g[1], b, c]", "fl[g[x_], y_]", "x y", "{{{1}, {fl[b, c]}}}"),
    ("fl[a, b, a, b]", "fl[x_, x_]", "x", "{{{fl[a, b]}}}"),
    ("fl[a, b, c]", "fl[x_, y__]", "x y", "{{{a}, {b, c}}, {{fl[a, b]}, {c}}}"),
    ("fl[a, b, c]", "fl[x__, y_]", "x y", "{{{a}, {fl[b, c]}}, {{a, b}, {c}}}"),
    ("fl[a, b, c]", "fl[x___, y_]", "x y", "{{{}, {fl[a, b, c]}}, {{a}, {fl[b, c]}}, {{a, b}, {c}}}"),
    ("fl[a, b, c]", "fl[Longest[x_], y_]", "x y", "{{{fl[a, b]}, {c}}, {{a}, {fl[b, c]}}}"),
    ("fo[a, b, c]", "fo[x_, y_]", "x y", "{{{a}, {fo[b, c]}}, {{b}, {fo[a, c]}}, {{c}, {fo[a, b]}}, {{fo[a, b]}, {c}}, {{fo[a, c]}, {b}}, {{fo[b, c]}, {a}}}"),
    ("fo[a, b, c]", "fo[x__, y_]", "x y", "{{{a}, {fo[b, c]}}, {{b}, {fo[a, c]}}, {{c}, {fo[a, b]}}, {{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}}"),
    ("fo[a, b, c]", "fo[x_, y__]", "x y", "{{{a}, {b, c}}, {{b}, {a, c}}, {{c}, {a, b}}, {{fo[a, b]}, {c}}, {{fo[a, c]}, {b}}, {{fo[b, c]}, {a}}}"),
    ("fo[a, b, c]", "fo[a, x_]", "x", "{{{fo[b, c]}}}"),
    ("fo[a, a, b, b]", "fo[x_, x_]", "x", "{{{fo[a, b]}}, {{fo[a, b]}}, {{fo[a, b]}}, {{fo[a, b]}}}"),
    ("fo[a, b, g[1]]", "fo[g[x_], y_]", "x y", "{{{1}, {fo[a, b]}}}"),
    ("fo[a, b, c, d]", "fo[x_, y_, z_]", "x y z", "{{{a}, {b}, {fo[c, d]}}, {{a}, {c}, {fo[b, d]}}, {{a}, {d}, {fo[b, c]}}, {{b}, {a}, {fo[c, d]}}, {{b}, {c}, {fo[a, d]}}, {{b}, {d}, {fo[a, c]}}, {{c}, {a}, {fo[b, d]}}, {{c}, {b}, {fo[a, d]}}, {{c}, {d}, {fo[a, b]}}, {{d}, {a}, {fo[b, c]}}, {{d}, {b}, {fo[a, c]}}, {{d}, {c}, {fo[a, b]}}, {{a}, {fo[b, c]}, {d}}, {{a}, {fo[b, d]}, {c}}, {{a}, {fo[c, d]}, {b}}, {{b}, {fo[a, c]}, {d}}, {{b}, {fo[a, d]}, {c}}, {{b}, {fo[c, d]}, {a}}, {{c}, {fo[a, b]}, {d}}, {{c}, {fo[a, d]}, {b}}, {{c}, {fo[b, d]}, {a}}, {{d}, {fo[a, b]}, {c}}, {{d}, {fo[a, c]}, {b}}, {{d}, {fo[b, c]}, {a}}, {{fo[a, b]}, {c}, {d}}, {{fo[a, b]}, {d}, {c}}, {{fo[a, c]}, {b}, {d}}, {{fo[a, c]}, {d}, {b}}, {{fo[a, d]}, {b}, {c}}, {{fo[a, d]}, {c}, {b}}, {{fo[b, c]}, {a}, {d}}, {{fo[b, c]}, {d}, {a}}, {{fo[b, d]}, {a}, {c}}, {{fo[b, d]}, {c}, {a}}, {{fo[c, d]}, {a}, {b}}, {{fo[c, d]}, {b}, {a}}}"),
    ("fo[a, b, c, d]", "fo[x__, y_, z__]", "x y z", "{{{a}, {b}, {c, d}}, {{a}, {c}, {b, d}}, {{a}, {d}, {b, c}}, {{b}, {a}, {c, d}}, {{b}, {c}, {a, d}}, {{b}, {d}, {a, c}}, {{c}, {a}, {b, d}}, {{c}, {b}, {a, d}}, {{c}, {d}, {a, b}}, {{d}, {a}, {b, c}}, {{d}, {b}, {a, c}}, {{d}, {c}, {a, b}}, {{a}, {fo[b, c]}, {d}}, {{a}, {fo[b, d]}, {c}}, {{a}, {fo[c, d]}, {b}}, {{b}, {fo[a, c]}, {d}}, {{b}, {fo[a, d]}, {c}}, {{b}, {fo[c, d]}, {a}}, {{c}, {fo[a, b]}, {d}}, {{c}, {fo[a, d]}, {b}}, {{c}, {fo[b, d]}, {a}}, {{d}, {fo[a, b]}, {c}}, {{d}, {fo[a, c]}, {b}}, {{d}, {fo[b, c]}, {a}}, {{a, b}, {c}, {d}}, {{a, b}, {d}, {c}}, {{a, c}, {b}, {d}}, {{a, c}, {d}, {b}}, {{a, d}, {b}, {c}}, {{a, d}, {c}, {b}}, {{b, c}, {a}, {d}}, {{b, c}, {d}, {a}}, {{b, d}, {a}, {c}}, {{b, d}, {c}, {a}}, {{c, d}, {a}, {b}}, {{c, d}, {b}, {a}}}"),
    ("fo[a, b, c]", "fo[x___, y_]", "x y", "{{{}, {fo[a, b, c]}}, {{a}, {fo[b, c]}}, {{b}, {fo[a, c]}}, {{c}, {fo[a, b]}}, {{a, b}, {c}}, {{a, c}, {b}}, {{b, c}, {a}}}"),
    ("fo[a, b, c]", "fo[Longest[x_], y_]", "x y", "{{{fo[a, b]}, {c}}, {{fo[a, c]}, {b}}, {{fo[b, c]}, {a}}, {{a}, {fo[b, c]}}, {{b}, {fo[a, c]}}, {{c}, {fo[a, b]}}}"),
    ("fo[a, b, c, d]", "fo[x_, PatternSequence[y_, z_]]", "x y z", "{{{fo[a, b]}, {c}, {d}}, {{fo[a, b]}, {d}, {c}}, {{fo[a, c]}, {b}, {d}}, {{fo[a, c]}, {d}, {b}}, {{fo[a, d]}, {b}, {c}}, {{fo[a, d]}, {c}, {b}}, {{fo[b, c]}, {a}, {d}}, {{fo[b, c]}, {d}, {a}}, {{fo[b, d]}, {a}, {c}}, {{fo[b, d]}, {c}, {a}}, {{fo[c, d]}, {a}, {b}}, {{fo[c, d]}, {b}, {a}}}"),
    ("fo[1, 2, a]", "fo[x_Integer, y_]", "x y", "{{{1}, {fo[2, a]}}, {{2}, {fo[1, a]}}}"),
    ("fo[a, b, c]", "fo[x_ /; Length[{x}] == 1, y_]", "x y", "{{{a}, {fo[b, c]}}, {{b}, {fo[a, c]}}, {{c}, {fo[a, b]}}, {{fo[a, b]}, {c}}, {{fo[a, c]}, {b}}, {{fo[b, c]}, {a}}}"),
    // `x_Integer` takes no run of two elements or more, but is ordered as
    // an argument that takes runs.
    ("fo[1, 2, b]", "fo[a_, x_Integer]", "a x", "{{{fo[1, b]}, {2}}, {{fo[2, b]}, {1}}}"),
    ("fo[1, b, w]", "fo[a_, x_Integer]", "a x", "{{{fo[b, w]}, {1}}}"),
    ("fo[1, 2, b, w]", "fo[a_, x_Integer, z_]", "a x z", "{{{1}, {2}, {fo[b, w]}}, {{2}, {1}, {fo[b, w]}}, {{b}, {1}, {fo[2, w]}}, {{b}, {2}, {fo[1, w]}}, {{w}, {1}, {fo[2, b]}}, {{w}, {2}, {fo[1, b]}}, {{fo[1, b]}, {2}, {w}}, {{fo[1, w]}, {2}, {b}}, {{fo[2, b]}, {1}, {w}}, {{fo[2, w]}, {1}, {b}}, {{fo[b, w]}, {1}, {2}}, {{fo[b, w]}, {2}, {1}}}"),
    // Not a call of the head.
    ("a", "fl[x_]", "x", "{}"),
    // Mathematica's second pass for `Flat` without `OneIdentity`, which
    // gives the same with `fl[a]` wrapped first.
    ("fl[a, b, c]", "fl[x_, y_ : 0]", "x y", "{{{a}, {fl[b, c]}}, {{fl[a, b]}, {c}}, {{fl[a, b, c]}, {0}}}"),
];

/// `ReplaceList` in Mathematica 15 for `OneIdentity` heads with defaults.
/// The patterns of `Orderless` heads are written in Mathematica's order,
/// which evaluation gives them in RT-Math too.
#[rustfmt::skip]
const ONE_IDENTITY: &[(&str, &str, &str, &str)] = &[
    ("di[a]", "di[x_.]", "x", "{{{di[a]}}}"),
    ("a", "di[x_.]", "x", "{{{a}}}"),
    ("di[a, b]", "di[x_., y_]", "x y", "{{{a}, {b}}, {{0}, {di[a, b]}}}"),
    ("di[a, b]", "di[x___, y_.]", "x y", "{{{a}, {b}}, {{di[a, b]}, {0}}}"),
    ("di[a]", "di[x___, y_.]", "x y", "{{{}, {a}}, {{di[a]}, {0}}}"),
    ("di[a]", "di[x_, y_ : 5, z_.]", "x y z", "{{{di[a]}, {5}, {0}}}"),
    ("di[a, b]", "di[x_ /; SameQ[x, di[a, b]], y_.]", "x y", "{{{di[a, b]}, {0}}}"),
    ("odi[a, b]", "odi[y_., x_]", "x y", "{{{b}, {a}}, {{a}, {b}}, {{odi[a, b]}, {0}}}"),
    ("a", "odi[y_., x_]", "x y", "{{{a}, {0}}}"),
    ("odi[a, b]", "odi[x_., y_., z_.]", "x y z", "{{{a}, {b}, {0}}, {{b}, {a}, {0}}, {{a}, {0}, {b}}, {{b}, {0}, {a}}, {{odi[a, b]}, {0}, {0}}, {{0}, {a}, {b}}, {{0}, {b}, {a}}, {{0}, {odi[a, b]}, {0}}, {{0}, {0}, {odi[a, b]}}}"),
    ("odi[a, b, c]", "odi[x_., y_., z_.]", "x y z", "{{{a}, {b}, {c}}, {{a}, {c}, {b}}, {{b}, {a}, {c}}, {{b}, {c}, {a}}, {{c}, {a}, {b}}, {{c}, {b}, {a}}, {{odi[a, b, c]}, {0}, {0}}, {{0}, {odi[a, b, c]}, {0}}, {{0}, {0}, {odi[a, b, c]}}}"),
    ("g[a]", "odi[x_., y_.]", "x y", "{{{g[a]}, {0}}, {{0}, {g[a]}}}"),
    ("di[]", "di[x_.]", "x", "{{{di[]}}, {{0}}}"),
    ("di[]", "di[x_., y_.]", "x y", "{{{di[]}, {0}}, {{0}, {di[]}}, {{0}, {0}}}"),
    ("di[]", "di[x___, y_.]", "x y", "{{{di[]}, {0}}}"),
    ("di[a]", "di[x_., y_.]", "x y", "{{{di[a]}, {0}}, {{0}, {di[a]}}}"),
    ("di[]", "di[x_., y___]", "x y", "{{{0}, {di[]}}}"),
    // No default: `OneIdentity` changes nothing.
    ("a", "dn[x_, y_.]", "x y", "{}"),
    ("a", "dn[x_, y_ : 1]", "x y", "{{{a}, {1}}}"),
    ("fdi[a, b, c]", "fdi[x_, y_.]", "x y", "{{{a}, {fdi[b, c]}}, {{fdi[a, b]}, {c}}, {{fdi[a, b, c]}, {0}}}"),
    ("a", "fdi[x_, y_.]", "x y", "{{{a}, {0}}}"),
    ("g[a]", "fdi[x_, y_.]", "x y", "{{{g[a]}, {0}}}"),
    ("fdi[a, b]", "fdi[x_., y_.]", "x y", "{{{a}, {b}}, {{fdi[a, b]}, {0}}, {{0}, {fdi[a, b]}}}"),
    ("fdi[a, b]", "fdi[x__, y_.]", "x y", "{{{a}, {b}}, {{fdi[a, b]}, {0}}}"),
    ("pdi[a, b, c]", "pdi[y_., x_]", "x y", "{{{pdi[b, c]}, {a}}, {{pdi[a, c]}, {b}}, {{pdi[a, b]}, {c}}, {{c}, {pdi[a, b]}}, {{b}, {pdi[a, c]}}, {{a}, {pdi[b, c]}}, {{pdi[a, b, c]}, {0}}}"),
    ("a", "pdi[y_., x_]", "x y", "{{{a}, {0}}}"),
    ("pdi[a, b]", "pdi[x_., y_., z_]", "x y z", "{{{a}, {0}, {b}}, {{b}, {0}, {a}}, {{0}, {a}, {b}}, {{0}, {b}, {a}}, {{0}, {0}, {pdi[a, b]}}}"),
    ("pdi[a, b]", "pdi[x_Integer : 0, y_]", "x y", "{{{0}, {pdi[a, b]}}}"),
];

#[test]
fn one_identity_matches_as_mathematica() {
    let wrong = wrong(ONE_IDENTITY);
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn flat_matches_as_mathematica() {
    let wrong = wrong(FLAT);
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The cases of `table` whose matches are not Mathematica's.
fn wrong(table: &[(&str, &str, &str, &str)]) -> Vec<String> {
    table
        .iter()
        .filter_map(|&(e, p, names, expected)| {
            let got = replace_list(e, p, names);
            (got != expected).then(|| format!("{e} against {p}: {got}, expected {expected}"))
        })
        .collect()
}

#[test]
fn orderless_matches_as_mathematica() {
    let wrong = wrong(ORDERLESS);
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn matches_as_mathematica() {
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(e, p, names, expected)| {
            let got = replace_list(e, p, names);
            (got != expected).then(|| format!("{e} against {p}: {got}, expected {expected}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn matches_without_evaluation() {
    let p = pattern("f[x_, y__]");
    assert!(matches(&p, &expr("f[a, b]")));
    assert!(!matches(&p, &expr("f[a]")));
    assert!(!matches(&p, &expr("g[a, b]")));
    assert!(matches(&pattern("f[a]"), &expr("f[a]")));
}

#[test]
fn bindings() {
    let p = pattern("f[x_, y___, z_ | w_]");
    let flow = p.for_each_match(&expr("f[a, b, c]"), &mut NoEvaluation, |b| {
        let values: Vec<_> = b.iter().map(|(n, v)| (n, v.map(<[Expr]>::len))).collect();
        assert_eq!(
            values,
            [
                (name("x"), Some(1)),
                (name("y"), Some(1)),
                (name("z"), Some(1)),
                (name("w"), None)
            ]
        );
        assert_eq!(b.get(name("y")), Some(&[expr("b")][..]));
        // Not a name of the pattern.
        assert_eq!(b.get(name("a")), None);
        ControlFlow::Break(7)
    });
    assert_eq!(flow, Ok(ControlFlow::Break(7)));
}

#[test]
fn sequences_share_the_arguments() {
    let e = expr("f[a, b, c, d]");
    let _ = pattern("f[_, x__]").for_each_match(&e, &mut NoEvaluation, |b| {
        let x = b.get(name("x")).unwrap();
        assert_eq!(x.as_ptr(), e.args()[1..].as_ptr());
        ControlFlow::Break(())
    });
}

#[test]
fn break_stops_matching() {
    let mut calls = 0;
    let flow =
        pattern("f[x___, y___]").for_each_match(&expr("f[a, b, c]"), &mut NoEvaluation, |_| {
            calls += 1;
            if calls == 2 {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        });
    assert!(flow.unwrap().is_break());
    assert_eq!(calls, 2);
}

#[test]
fn long_and_deep_patterns() {
    // Many arguments: 10 000 blanks, then a sequence.
    let n = 10_000;
    let blanks = vec![Expr::normal(system::Blank, []); n];
    let x = Expr::normal(
        system::Pattern,
        [
            Expr::symbol(name("x")),
            Expr::normal(system::BlankSequence, []),
        ],
    );
    let p = Pattern::new(&Expr::normal(name("f"), blanks.into_iter().chain([x]))).unwrap();
    let e = Expr::normal(name("f"), (0..=n as i64).map(Expr::from));
    assert!(matches(&p, &e));
    // As deep as the parser allows.
    let (mut p, mut e) = (String::from("x_"), String::from("a"));
    for _ in 0..MAX_DEPTH - 2 {
        p = format!("g[{p}]");
        e = format!("g[{e}]");
    }
    assert!(matches(&pattern(&p), &expr(&e)));
}

#[test]
fn held_rationals_are_not_numbers() {
    // RFC 0002 deviation 16: the held call Rational[1, 2] and the number
    // 1/2 are different literals, though Mathematica matches them.
    let number = expr("Rational[1, 2]");
    let held = parse("Rational[1, 2]", &Contexts::default()).unwrap();
    assert!(number.is_atom() && !held.is_atom());
    assert!(!matches(&Pattern::new(&held).unwrap(), &number));
    assert!(!matches(&Pattern::new(&number).unwrap(), &held));
    // With blanks, both match by their parts.
    let p = pattern("Rational[x_, 2]");
    assert!(matches(&p, &number) && matches(&p, &held));
}

/// What `p` asks of [`Toy`] matching `e` until the first match.
fn asked(e: &str, p: &str) -> Vec<String> {
    let mut toy = Toy::default();
    let flow = pattern(p).for_each_match(&expr(e), &mut toy, |_| ControlFlow::Break(()));
    assert!(flow.is_ok());
    toy.log
}

#[test]
fn conditions_see_the_names_of_their_pattern() {
    // As in Mathematica: x is bound before y, but the condition on y does
    // not see it; a condition around everything sees every name.
    assert_eq!(asked("f[2, 3]", "f[x_, y_ /; x < y]"), ["condition x < 3"]);
    assert_eq!(asked("f[2, 3]", "f[x_, y_] /; x < y"), ["condition 2 < 3"]);
    assert_eq!(
        asked("f[2, g[3]]", "f[x_, g[y_, x_ /; x < y]]"),
        Vec::<String>::new()
    );
    assert_eq!(
        asked("f[1, g[1, 3]]", "f[x_, g[x_, y_] /; x < y]"),
        ["condition 1 < 3"]
    );
    // A name without a value leaves nothing; the condition's scoping
    // constructs are renamed (checked against Mathematica).
    // (Asked again for the second alternative, as the first fails.)
    assert_eq!(
        asked("f[a]", "f[(x_ | y_) /; h[x, y]]"),
        ["condition h[a]", "condition h[a]"]
    );
    assert_eq!(
        asked("f[a]", "f[x_ /; h[Function[y, x + y]]]"),
        ["condition h[Function[y$, a + y$]]"]
    );
    // A test is given each element of a sequence.
    assert_eq!(
        asked("f[1, 2]", "f[x__?IntegerQ]"),
        ["test IntegerQ[1]", "test IntegerQ[2]"]
    );
}

#[test]
fn defaults_are_asked_of_the_host() {
    // Argument 2 of 3 of g3.
    assert_eq!(asked("g3[a, b]", "g3[x_, y_., z_]"), ["default g3 2 3"]);
    // Only for a missing element, and only with a symbol head.
    assert!(asked("g3[a, b, c]", "g3[x_, y_., z_]").is_empty());
    assert!(asked("g3[a]", "_[x_, y_.]").is_empty());
    assert!(asked("g3[]", "g3[PatternSequence[x_., y_.]]").is_empty());
    // A default given in the pattern is not asked for.
    assert!(asked("g3[]", "g3[x_:1]").is_empty());
}

#[test]
fn the_host_can_stop_matching() {
    let p = pattern("f[x___, y___, z___]");
    let e = expr("f[1, 2, 3, 4, 5, 6, 7, 8]");
    let mut toy = Toy {
        limit: Some(20),
        ..Toy::default()
    };
    let flow = p.for_each_match(&e, &mut toy, |_| ControlFlow::<()>::Continue(()));
    assert_eq!(flow, Err(Stop::Limit));
    assert_eq!(toy.steps, 21);
    // Without a limit, all 45 matches come.
    let mut toy = Toy::default();
    let mut count = 0;
    let flow = p.for_each_match(&e, &mut toy, |_| {
        count += 1;
        ControlFlow::<()>::Continue(())
    });
    assert_eq!((flow, count), (Ok(ControlFlow::Continue(())), 45));
    // An error in a condition.
    let flow = pattern("f[x_ /; stop]").matches(&expr("f[1]"), &mut Toy::default());
    assert_eq!(flow, Err(Stop::Condition));
}

#[test]
fn no_evaluation() {
    // Only a literal True holds; tests never do; there are no defaults.
    assert!(matches(&pattern("f[x_ /; True]"), &expr("f[1]")));
    assert!(!matches(&pattern("f[x_ /; 1 < 2]"), &expr("f[1]")));
    assert!(!matches(&pattern("f[_?IntegerQ]"), &expr("f[1]")));
    assert!(!matches(&pattern("g1[x_.]"), &expr("g1[]")));
    assert!(matches(&pattern("g1[x_:0]"), &expr("g1[]")));
}

#[test]
fn long_repeats() {
    let f = || Expr::symbol(name("f"));
    // a.. and _Integer.. are checked in a loop.
    let n = 100_000;
    let e = Expr::normal(f(), (0..n).map(|_| expr("a")));
    assert!(matches(&pattern("f[a..]"), &e));
    assert!(matches(&pattern("f[x:(_Symbol..)]"), &e));
    let ints = Expr::normal(f(), (0..n).map(Expr::from));
    assert!(matches(&pattern("f[_Integer..]"), &ints));
    assert!(!matches(&pattern("f[_Integer.., a]"), &ints));
    // Other repeats nest one level per repetition.
    let pairs = Expr::normal(f(), (0..400).map(|i| Expr::from(i % 2)));
    assert!(matches(&pattern("f[PatternSequence[0, 1]..]"), &pairs));
    assert!(matches(
        &pattern("f[(x : PatternSequence[0, _])..]"),
        &pairs
    ));
}

/// `expr /. pattern :> rhs` at the top only: the first match of the
/// whole, else of a part; `none` when nothing matches.
fn replace_part(e: &str, p: &str, rhs: &str) -> String {
    let (e, p) = (expr(e), pattern(p));
    let rhs = Template::new(&expr(rhs), p.names());
    let toy = &mut Toy::default();
    let whole = p.for_each_match(&e, toy, |b| ControlFlow::Break(rhs.instantiate(b)));
    if let ControlFlow::Break(value) = whole.unwrap() {
        return print(&value);
    }
    let part = p.for_each_part_match(&e, toy, |part, b| {
        ControlFlow::Break(part.replaced(rhs.instantiate(b)))
    });
    match part.unwrap() {
        ControlFlow::Break(value) => print(&value),
        ControlFlow::Continue(()) => "none".to_owned(),
    }
}

/// Expression, pattern, right side, and Mathematica 15.0's
/// `Hold[expr] /. pattern :> rhs` (`none` for no change), with `fl` `Flat`,
/// `fo` `Flat` and `Orderless`, `fdi` `Flat` and `OneIdentity`.
#[rustfmt::skip]
const PARTS: &[(&str, &str, &str, &str)] = &[
    ("fl[a, b, c]", "fl[a, b]", "x", "fl[x, c]"),
    ("fl[a, b, c]", "fl[b, c]", "x", "fl[a, x]"),
    ("fl[a, b, a, b]", "fl[a, b]", "x", "fl[x, a, b]"),
    ("fl[a, b, c]", "fl[b]", "x", "fl[a, x, c]"),
    ("fl[a, b, c]", "fl[]", "x", "fl[x, a, b, c]"),
    ("fl[a, 1, 2, b]", "fl[x_Integer, y_Integer]", "g[x, y]", "fl[a, g[1, 2], b]"),
    ("fl[a, 1, 2, 3, b]", "fl[x_Integer, y_Integer]", "g[x, y]", "fl[a, g[1, 2], 3, b]"),
    ("fl[1, 2, 3, 4]", "fl[x_Integer, y_Integer] /; x > 1", "g[x, y]", "fl[1, g[2, 3], 4]"),
    ("fl[1, a, 2, 3]", "fl[x__Integer]", "g[x]", "fl[1, a, g[2, 3]]"),
    ("fl[a, b]", "fl[x___] /; SameQ[{x}, {}]", "e", "fl[e, a, b]"),
    ("fl[a, fl[a, b], b, c]", "fl[a, b]", "x", "none"),
    ("fo[a, b, c]", "fo[a, c]", "x", "fo[b, x]"),
    ("fo[a, 1, b, 2]", "fo[x_Integer, y_Integer]", "g[x, y]", "fo[a, b, g[1, 2]]"),
    ("fo[a, b]", "fo[]", "x", "fo[a, b, x]"),
    ("fdi[a, b, c]", "fdi[a, b]", "x", "fdi[x, c]"),
    // Not `Flat`.
    ("o[a, b, c]", "o[a, c]", "x", "none"),
    // Wrappers.
    ("fl[a, b, c]", "p : fl[a, b]", "g[p]", "fl[g[fl[a, b]], c]"),
    ("fl[a, b, c]", "(p : fl[x_, y_]) /; SameQ[x, b]", "g[p]", "fl[a, g[fl[b, c]]]"),
    ("fl[a, b, c]", "Except[q, fl[a, b]]", "x", "fl[x, c]"),
    ("fl[a, b, c]", "Longest[fl[a, b]]", "x", "fl[x, c]"),
    ("fl[a, b, c]", "HoldPattern[fl[a, b]]", "x", "fl[x, c]"),
    ("fl[a, b, c]", "fl[a, b] | fl[q]", "x", "none"),
    ("fl[a, b, c]", "x_fl /; SameQ[x, fl[a, b]]", "x", "none"),
    ("fl[a, b, c]", "(h : fl)[a, b]", "h", "none"),
    ("fl[a, b, c]", "_[a, b]", "x", "none"),
];

#[test]
fn parts_of_flat_calls_match_as_in_mathematica() {
    let wrong: Vec<String> = PARTS
        .iter()
        .filter_map(|&(e, p, rhs, expected)| {
            let got = replace_part(e, p, rhs);
            (got != expected).then(|| format!("{e} /. {p} :> {rhs}: {got}, expected {expected}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The order of the tries, the whole first, as Mathematica's conditions
/// show it for a `Flat`, `Orderless` and `OneIdentity` head.
#[test]
fn parts_are_tried_longest_first() {
    let p = pattern("fo[x_, y_] /; SameQ[{x, y}, q]");
    let e = expr("fo[a, b, c]");
    let mut toy = Toy::default();
    let whole = p.for_each_match(&e, &mut toy, |_| ControlFlow::Break(()));
    assert!(whole.unwrap().is_continue());
    let part = p.for_each_part_match(&e, &mut toy, |_, _| ControlFlow::Break(()));
    assert!(part.unwrap().is_continue());
    let pairs: Vec<&str> = toy
        .log
        .iter()
        .map(|l| {
            l.strip_prefix("condition ")
                .and_then(|l| l.strip_suffix(" === q"))
                .unwrap_or(l)
        })
        .collect();
    assert_eq!(
        pairs,
        [
            "{a, fo[b, c]}",
            "{b, fo[a, c]}",
            "{c, fo[a, b]}",
            "{fo[a, b], c}",
            "{fo[a, c], b}",
            "{fo[b, c], a}",
            "{a, b}",
            "{b, a}",
            "{a, c}",
            "{c, a}",
            "{b, c}",
            "{c, b}",
        ]
    );
}
