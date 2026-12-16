// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `InputForm`: expressions as Mathematica's `InputForm` writes them, with
//! operators.
//!
//! The text is Mathematica's (checked 2026-12-09), with these differences
//! (RFC 0002, "Parser implementation"):
//!
//! - Nested `Flat` heads print as Mathematica prints the flattened
//!   expression (deviation 13): `Plus[Plus[a, b], c]` is `a + b + c`, where
//!   Mathematica writes `(a + b) + c`.
//! - A product with a leading -1 keeps no parentheses that the sign folding
//!   of deviation 12 makes needless: `Times[-1, a, b]` is `-a*b` and
//!   `Times[-1, a, Power[b, -1]]` is `-a/b`, where Mathematica writes
//!   `-(a*b)` and `-(a/b)`. `-(2*a)` keeps them, since `-2*a` would read
//!   -2 as a number.
//! - No stray spaces: `!a`, `a && !b`, `#1 + 1 &`, `a =.` and `a;`, where
//!   Mathematica writes ` !a`, `a &&  !b`, `#1 + 1 & `, `a =. ` and `a; `.
//! - An operand of `..` or `...` whose text ends with a dot is followed by a
//!   space: `a . 1. ..`, where Mathematica writes `a . 1...`, which reads
//!   back as `RepeatedNull[a . 1]`; and `Repeated[1.]` is `(1.)..`, where
//!   Mathematica writes `1...`.
//! - A minus before text that starts with a sign is written with
//!   parentheses: `Times[-1, PreDecrement[a]]` is `-(--a)`, where
//!   Mathematica writes `---a`, which reads back as `--(-a)`.
//! - Characters beyond ASCII are written as themselves, as in `FullForm`.
//! - Forms Mathematica writes in a way that does not read back are written
//!   as `h[args]`: `SlotSequence["a"]` (Mathematica: `##a`, which reads as
//!   `##1*a`), `Slot["a b"]` (`#"a b"`), `CompoundExpression[Null]` (`; `).
//!
//! The text reads back as an expression that evaluates to the same one,
//! but not always as the same tree: `a/x^2` reads back with
//! `Power[Power[x, 2], -1]`, `1/3` as `Times[1, Power[3, -1]]`, `Sqrt[x]`
//! as itself and `%` as `Out[]`, as in Mathematica.

use core::fmt;

use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_num::{Integer, Number};

use super::{ShortNames, write_string, write_symbol};
use crate::context::Contexts;

#[cfg(test)]
mod tests;

/// An expression in `InputForm`: the text Mathematica's `InputForm` writes,
/// with operators (`a + b^2`, `f /@ {x, y}`, `x_ -> 1`).
///
/// Reading the text back gives an expression that evaluates to the same
/// one, though not always the same tree: nested `Flat` heads come back
/// flattened, rationals as `Times[n, Power[d, -1]]` and `a/x^2` with
/// `Power[Power[x, 2], -1]`, as in Mathematica. See the module
/// documentation for where the text differs from Mathematica's.
///
/// ```
/// use rtm_lang::{Contexts, input_form, parse};
///
/// let ctx = Contexts::default();
/// let e = parse("Plus[Times[-1, a, b], Power[x, -1], f[x_]]", &ctx).unwrap();
/// assert_eq!(input_form(&e, &ctx).to_string(), "-a*b + x^(-1) + f[x_]");
/// ```
pub fn input_form<'a>(expr: &'a Expr, ctx: &'a Contexts) -> InputForm<'a> {
    InputForm { expr, ctx }
}

/// The [`Display`](fmt::Display) of an expression in `InputForm`; see
/// [`input_form`].
#[derive(Debug, Clone, Copy)]
pub struct InputForm<'a> {
    expr: &'a Expr,
    ctx: &'a Contexts,
}

impl fmt::Display for InputForm<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Pieces still to write, the next one last. An expression is
        // replaced by the pieces of its layout, so nesting costs heap, not
        // stack.
        let mut stack = vec![Piece::Expr(self.expr.clone(), 0)];
        let mut names = ShortNames::new(self.ctx);
        while let Some(piece) = stack.pop() {
            match piece {
                Piece::Str(s) => f.write_str(s)?,
                Piece::Text(s) => f.write_str(&s)?,
                Piece::Symbol(id) => write_symbol(f, &mut names, id)?,
                Piece::Expr(expr, min) => {
                    let layout = layout(&expr);
                    let parens = layout.prec < min;
                    if parens {
                        stack.push(Piece::Str(")"));
                    }
                    stack.extend(layout.pieces.into_iter().rev());
                    if parens {
                        stack.push(Piece::Str("("));
                    }
                }
            }
        }
        Ok(())
    }
}

// --- Precedences --------------------------------------------------------------

// How tightly each printed form binds: Mathematica's `Precedence` times ten,
// as the parser's binding powers (`ops`). An operand that binds less
// tightly than its place requires is put in parentheses.

/// Symbols, strings, non-negative numbers, lists, slots, blanks.
const ATOM: u16 = u16::MAX;
/// `h[args]`, `e[[i]]`, `Sqrt[x]`.
const CALL: u16 = crate::ops::CALL;
const MESSAGE: u16 = 7500;
const PATTERN_TEST: u16 = 6800;
/// The head of `h[args]` or `e[[i]]` binds at least as tightly as `p?f`:
/// `PatternTest[p, f][x]` is `p?f[x]`, as the parser reads it.
const HEAD: u16 = PATTERN_TEST;
const INCREMENT: u16 = 6600;
const COMPOSITION: u16 = 6500;
const RIGHT_COMPOSITION: u16 = 6480;
const MAP: u16 = 6200;
const FACTORIAL: u16 = 6100;
const POWER: u16 = 5900;
const NON_COMMUTATIVE: u16 = 5100;
const DOT: u16 = 4900;
/// `-x` and negative numbers.
const MINUS: u16 = 4800;
/// `a/b` and rationals.
const DIVIDE: u16 = 4700;
const TIMES: u16 = 4000;
const PLUS: u16 = 3100;
const SPAN: u16 = 3050;
const COMPARE: u16 = 2900;
const SAME: u16 = 2895;
const NOT: u16 = 2300;
/// `&&` and `||`: Mathematica writes `(a && b) || c` and `a || (b && c)`,
/// as if they bound equally tightly.
const AND_OR: u16 = 2150;
const REPEATED: u16 = 1700;
const ALTERNATIVES: u16 = 1600;
const PATTERN: u16 = 1500;
const OPTIONAL: u16 = 1400;
const STRING_EXPRESSION: u16 = 1350;
const CONDITION: u16 = 1300;
const TWO_WAY_RULE: u16 = 1250;
const RULE: u16 = 1200;
const REPLACE: u16 = 1100;
const ASSIGN_OP: u16 = 1000;
const FUNCTION: u16 = 900;
const SET: u16 = 400;
const COMPOUND: u16 = 100;

/// How a head with an ordinary operator form is written.
#[derive(Debug, Clone, Copy)]
enum Style {
    /// `a . b . c`, with nested runs flattened (deviation 13).
    Flat(&'static str, u16),
    /// `a == b == c`, `a | b | c`: a run of operands, kept nested.
    Run(&'static str, u16),
    /// `a /. b`, grouped to the left.
    Left(&'static str, u16),
    /// `a -> b`, grouped to the right.
    Right(&'static str, u16),
    /// `!a`.
    Prefix(&'static str, u16),
    /// `a!`.
    Postfix(&'static str, u16),
}

/// Heads with an ordinary operator form. `Plus`, `Times`, `Power`, the
/// patterns, slots and a few others are laid out by their own functions.
const STYLES: &[(SymbolId, Style)] = {
    use Style::{Flat, Left, Postfix, Prefix, Right, Run};
    &[
        (system::Dot, Flat(" . ", DOT)),
        (system::NonCommutativeMultiply, Flat("**", NON_COMMUTATIVE)),
        (system::And, Flat(" && ", AND_OR)),
        (system::Or, Flat(" || ", AND_OR)),
        (system::Composition, Flat(" @* ", COMPOSITION)),
        (system::RightComposition, Flat(" /* ", RIGHT_COMPOSITION)),
        (system::StringExpression, Flat("~~", STRING_EXPRESSION)),
        (system::Alternatives, Run(" | ", ALTERNATIVES)),
        (system::SameQ, Run(" === ", SAME)),
        (system::UnsameQ, Run(" =!= ", SAME)),
        (system::Equal, Run(" == ", COMPARE)),
        (system::Unequal, Run(" != ", COMPARE)),
        (system::Less, Run(" < ", COMPARE)),
        (system::LessEqual, Run(" <= ", COMPARE)),
        (system::Greater, Run(" > ", COMPARE)),
        (system::GreaterEqual, Run(" >= ", COMPARE)),
        (system::ReplaceAll, Left(" /. ", REPLACE)),
        (system::ReplaceRepeated, Left(" //. ", REPLACE)),
        (system::Condition, Left(" /; ", CONDITION)),
        (system::Rule, Right(" -> ", RULE)),
        (system::RuleDelayed, Right(" :> ", RULE)),
        (system::TwoWayRule, Right(" <-> ", TWO_WAY_RULE)),
        (system::AddTo, Right(" += ", ASSIGN_OP)),
        (system::SubtractFrom, Right(" -= ", ASSIGN_OP)),
        (system::TimesBy, Right(" *= ", ASSIGN_OP)),
        (system::DivideBy, Right(" /= ", ASSIGN_OP)),
        (system::ApplyTo, Right(" //= ", ASSIGN_OP)),
        (system::Set, Right(" = ", SET)),
        (system::SetDelayed, Right(" := ", SET)),
        (system::UpSet, Right(" ^= ", SET)),
        (system::UpSetDelayed, Right(" ^:= ", SET)),
        (system::Map, Right(" /@ ", MAP)),
        (system::MapAll, Right(" //@ ", MAP)),
        (system::Apply, Right(" @@ ", MAP)),
        (system::MapApply, Right(" @@@ ", MAP)),
        (system::Not, Prefix("!", NOT)),
        (system::PreIncrement, Prefix("++", INCREMENT)),
        (system::PreDecrement, Prefix("--", INCREMENT)),
        (system::Factorial, Postfix("!", FACTORIAL)),
        (system::Factorial2, Postfix("!!", FACTORIAL)),
        (system::Increment, Postfix("++", INCREMENT)),
        (system::Decrement, Postfix("--", INCREMENT)),
        (system::Function, Postfix(" &", FUNCTION)),
        (system::Unset, Postfix(" =.", SET)),
    ]
};

// --- Layout -------------------------------------------------------------------

/// Part of the text: written as is, or an expression laid out in turn.
#[derive(Debug)]
enum Piece {
    /// An expression, in parentheses if it binds less tightly than the
    /// given precedence.
    Expr(Expr, u16),
    Str(&'static str),
    Text(String),
    /// A symbol, by its short or full name.
    Symbol(SymbolId),
}

/// An expression's text one level deep: how tightly it binds, and its
/// pieces.
#[derive(Debug)]
struct Layout {
    prec: u16,
    pieces: Vec<Piece>,
}

impl Layout {
    fn atom(piece: Piece) -> Layout {
        Layout {
            prec: ATOM,
            pieces: vec![piece],
        }
    }
}

fn layout(expr: &Expr) -> Layout {
    match expr.kind() {
        ExprKind::Symbol(id) => Layout::atom(Piece::Symbol(id)),
        ExprKind::String(s) => Layout::atom(Piece::Text(string_text(s))),
        ExprKind::Number(n) => number(n),
        // `<|a -> 1, b :> 2|>`, like a list. A normal expression
        // `Association[a -> 1]` (held, never evaluated) stays a call, as in
        // Mathematica.
        ExprKind::Association(a) => {
            let mut pieces = vec![Piece::Str("<|")];
            sequence(&mut pieces, a.rules(), ", ", 0);
            pieces.push(Piece::Str("|>"));
            Layout { prec: ATOM, pieces }
        }
        ExprKind::Normal { head, args } => head
            .as_symbol()
            .and_then(|id| operator(id, args))
            .unwrap_or_else(|| call(head, args)),
    }
}

/// `h[args]`: also every head without an operator form, and an operator
/// head whose arguments the operator cannot write (`Power[a]`).
fn call(head: &Expr, args: &[Expr]) -> Layout {
    let mut pieces = vec![Piece::Expr(head.clone(), HEAD), Piece::Str("[")];
    sequence(&mut pieces, args, ", ", 0);
    pieces.push(Piece::Str("]"));
    Layout { prec: CALL, pieces }
}

/// `7`, `-1.5`, `1/3`, ``1.5`30.``, `1 + 2*I`.
///
/// As Mathematica does, a complex number other than `I` is put in
/// parentheses as a factor (`(2*I)*x`, `(I/2)*x`), and one with a real part
/// as a term too (`x + (1 + 2*I)`, but `x + -2*I`).
fn number(n: &Number) -> Layout {
    let text = n.to_string();
    let prec = if n.is_complex() {
        if text == "I" {
            ATOM
        } else if is_exact_zero(&n.re()) {
            TIMES
        } else {
            PLUS
        }
    } else if n.as_rational().is_some() {
        DIVIDE
    } else if text.starts_with('-') {
        MINUS
    } else {
        ATOM
    };
    Layout {
        prec,
        pieces: vec![Piece::Text(text)],
    }
}

fn is_exact_zero(n: &Number) -> bool {
    n.is_zero() && n.is_exact()
}

/// `Infinity` for `DirectedInfinity[1]`, `-Infinity` for
/// `DirectedInfinity[-1]` and `ComplexInfinity` for `DirectedInfinity[]`,
/// as Mathematica writes them; other directions stay calls. `-Infinity` is
/// one piece, never folded into a sum (`a + -Infinity`, as Mathematica
/// writes it), but bracketed like a minus sign (`(-Infinity)^x`).
fn infinity(args: &[Expr]) -> Option<Layout> {
    let (prec, text) = match args {
        [] => (ATOM, "ComplexInfinity"),
        [d] => match d.as_number() {
            Some(n) if *n == Number::ONE => (ATOM, "Infinity"),
            Some(n) if *n == Number::MINUS_ONE => (MINUS, "-Infinity"),
            _ => return None,
        },
        _ => return None,
    };
    Some(Layout {
        prec,
        pieces: vec![Piece::Str(text)],
    })
}

/// The operator form of `head[args]`, if it has one for these arguments.
fn operator(head: SymbolId, args: &[Expr]) -> Option<Layout> {
    let one = args.len() == 1;
    let two = args.len() == 2;
    match head {
        system::Plus => plus(args),
        system::Times => times(args),
        system::Power => power(args),
        system::List => {
            let mut pieces = vec![Piece::Str("{")];
            sequence(&mut pieces, args, ", ", 0);
            pieces.push(Piece::Str("}"));
            Some(Layout { prec: ATOM, pieces })
        }
        system::DirectedInfinity => infinity(args),
        system::Part => part(args),
        system::CompoundExpression => compound(args),
        system::Span if (2..=3).contains(&args.len()) => Some(run(args, " ;; ", SPAN)),
        system::MessageName => message_name(args),
        system::Pattern => pattern(args),
        system::Optional => optional(args),
        system::PatternTest if two => Some(Layout {
            prec: PATTERN_TEST,
            pieces: vec![
                Piece::Expr(args[0].clone(), PATTERN_TEST + 1),
                Piece::Str("?"),
                // The parser takes one atom or bracketed expression after `?`.
                Piece::Expr(args[1].clone(), ATOM),
            ],
        }),
        system::Blank | system::BlankSequence | system::BlankNullSequence => {
            blank(head, args).map(|pieces| Layout { prec: ATOM, pieces })
        }
        system::Slot | system::SlotSequence => slot(head, args),
        system::Out => out(args),
        system::TagSet | system::TagSetDelayed if args.len() == 3 => Some(Layout {
            prec: SET,
            pieces: vec![
                Piece::Expr(args[0].clone(), SET + 1),
                Piece::Str(" /: "),
                Piece::Expr(args[1].clone(), SET + 1),
                Piece::Str(if head == system::TagSet {
                    " = "
                } else {
                    " := "
                }),
                Piece::Expr(args[2].clone(), SET),
            ],
        }),
        system::Repeated | system::RepeatedNull if one => Some(repeated(head, &args[0])),
        _ => styled(head, args),
    }
}

/// The layout of a head in [`STYLES`].
fn styled(head: SymbolId, args: &[Expr]) -> Option<Layout> {
    let &(_, style) = STYLES.iter().find(|(h, _)| *h == head)?;
    match style {
        Style::Flat(op, prec) => {
            let operands = flatten(head, args);
            (operands.len() >= 2).then(|| run(&operands, op, prec))
        }
        Style::Run(op, prec) => (args.len() >= 2).then(|| run(args, op, prec)),
        Style::Left(op, prec) => match args {
            [a, b] => Some(binary(a, op, b, prec, prec, prec + 1)),
            _ => None,
        },
        Style::Right(op, prec) => match args {
            [a, b] => Some(binary(a, op, b, prec, prec + 1, prec)),
            _ => None,
        },
        Style::Prefix(op, prec) => match args {
            [a] => Some(Layout {
                prec,
                pieces: vec![Piece::Str(op), Piece::Expr(a.clone(), prec + 1)],
            }),
            _ => None,
        },
        Style::Postfix(op, prec) => match args {
            [a] => Some(Layout {
                prec,
                pieces: vec![Piece::Expr(a.clone(), prec + 1), Piece::Str(op)],
            }),
            _ => None,
        },
    }
}

/// `a op b`, each operand in parentheses below its precedence.
fn binary(a: &Expr, op: &'static str, b: &Expr, prec: u16, left: u16, right: u16) -> Layout {
    Layout {
        prec,
        pieces: vec![
            Piece::Expr(a.clone(), left),
            Piece::Str(op),
            Piece::Expr(b.clone(), right),
        ],
    }
}

/// `a op b op c`, each operand that binds no more tightly than the
/// operator in parentheses: `(a == b) == c`.
fn run(operands: &[Expr], op: &'static str, prec: u16) -> Layout {
    let mut pieces = Vec::with_capacity(2 * operands.len());
    sequence(&mut pieces, operands, op, prec + 1);
    Layout { prec, pieces }
}

fn sequence(pieces: &mut Vec<Piece>, operands: &[Expr], sep: &'static str, min: u16) {
    for (i, operand) in operands.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Str(sep));
        }
        pieces.push(Piece::Expr(operand.clone(), min));
    }
}

/// The arguments of `head[args]` with arguments of the same head spliced
/// in, at any depth: deviation 13.
pub(super) fn flatten(head: SymbolId, args: &[Expr]) -> Vec<Expr> {
    let mut out = Vec::with_capacity(args.len());
    let mut todo: Vec<&Expr> = args.iter().rev().collect();
    while let Some(e) = todo.pop() {
        if e.has_head(head) {
            todo.extend(e.args().iter().rev());
        } else {
            out.push(e.clone());
        }
    }
    out
}

/// `args` in the user order, `Sort`'s (RFC 0001, "Canonical order"), when
/// they are in the canonical order: the evaluator stores sums and products
/// in that order, and they print in the user order, as Mathematica prints
/// them. Arguments in another order come from an unevaluated expression
/// (`Hold[b + a]`) and print as they are, as in Mathematica.
pub(super) fn user_ordered(mut args: Vec<Expr>) -> Vec<Expr> {
    if args.windows(2).all(|w| w[0] <= w[1])
        && args.windows(2).any(|w| w[0].user_cmp(&w[1]).is_gt())
    {
        args.sort_by(Expr::user_cmp);
    }
    args
}

// --- Sums, products and powers -------------------------------------------------

/// `a + b - c`: a term after the first with a negative coefficient is
/// written after ` - `, negated.
fn plus(args: &[Expr]) -> Option<Layout> {
    let terms = user_ordered(flatten(system::Plus, args));
    let (first, rest) = terms.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let mut pieces = vec![Piece::Expr(first.clone(), PLUS + 1)];
    for term in rest {
        match negated_term(term) {
            Some(negated) => {
                pieces.push(Piece::Str(" - "));
                pieces.push(Piece::Expr(negated, PLUS + 1));
            }
            None => {
                pieces.push(Piece::Str(" + "));
                pieces.push(Piece::Expr(term.clone(), PLUS + 1));
            }
        }
    }
    Some(Layout { prec: PLUS, pieces })
}

/// The negation of a term written after ` - `: a negative integer or real
/// (not a rational: Mathematica writes `a + -2/3`, nor a complex number:
/// `a + -2*I`), or a product whose first factor is a negative number.
fn negated_term(term: &Expr) -> Option<Expr> {
    if let Some(n) = term.as_number() {
        return (n.as_rational().is_none() && n.is_negative()).then(|| Expr::number(-n));
    }
    negated_product(term)
}

/// The negation of a product written after a minus sign in a sum: one whose
/// first factor is a negative number, or a complex number that looks
/// negative (`a - (1 + 2*I)*b`, `a - (2*I)*b`, as Mathematica writes them).
pub(super) fn negated_product(term: &Expr) -> Option<Expr> {
    if !term.has_head(system::Times) {
        return None;
    }
    let factors = flatten(system::Times, term.args());
    if let [first, rest @ ..] = factors.as_slice()
        && !rest.is_empty()
        && let Some(c) = first.as_number().filter(|c| looks_negative(c))
    {
        return Some(Expr::normal(
            system::Times,
            core::iter::once(Expr::number(-c)).chain(rest.iter().cloned()),
        ));
    }
    negate_product(&factors)
}

/// Whether a complex number is written negated in a sum: its real part is
/// negative, or 0 (exact or not) and its imaginary part negative.
pub(super) fn looks_negative(c: &Number) -> bool {
    let re = c.re();
    c.is_complex() && (re.is_negative() || re.is_zero() && c.im().is_negative())
}

/// The product of `factors` negated, if there are at least two and the
/// first is a negative number: a coefficient of -1 is dropped.
pub(super) fn negate_product(factors: &[Expr]) -> Option<Expr> {
    let (first, rest) = factors.split_first()?;
    let n = first.as_number().filter(|n| n.is_negative())?;
    if rest.is_empty() {
        return None;
    }
    let c = -n;
    Some(if is_integer_one(&c) {
        match rest {
            [single] => single.clone(),
            _ => Expr::normal(system::Times, rest.iter().cloned()),
        }
    } else {
        Expr::normal(
            system::Times,
            core::iter::once(Expr::number(c)).chain(rest.iter().cloned()),
        )
    })
}

fn is_integer_one(n: &Number) -> bool {
    n.as_integer().is_some_and(Integer::is_one)
}

/// A product: `-x`, `-1/3*a` or a quotient.
fn times(args: &[Expr]) -> Option<Layout> {
    let factors = user_ordered(flatten(system::Times, args));
    let (first, rest) = factors.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let first = first.as_number();
    if first == Some(&Number::MINUS_ONE) {
        return Some(minus(rest));
    }
    // Mathematica writes a leading -1/q apart: `-1/3*a`, `-1/3*(a*b)`.
    if let Some(q) = first
        .and_then(Number::as_rational)
        .filter(|q| q.numer().to_i64() == Some(-1))
    {
        let mut pieces = vec![Piece::Text(format!("-1/{}*", q.denom()))];
        match rest {
            [single] if denominator(single).is_none() => {
                pieces.push(Piece::Expr(single.clone(), TIMES + 1));
            }
            _ => push_layout(&mut pieces, quotient(rest), TIMES + 1),
        }
        return Some(Layout {
            prec: TIMES,
            pieces,
        });
    }
    Some(quotient(&factors))
}

/// `-x` for `Times[-1, x]`, and `-a*b` for `Times[-1, a, b]`.
fn minus(rest: &[Expr]) -> Layout {
    if let [single] = rest {
        // `-1*2.5`: `-2.5` would be a number.
        if let Some(n) = single.as_number()
            && n.as_rational().is_none()
            && !n.is_complex()
            && !n.to_string().starts_with('-')
        {
            return Layout {
                prec: TIMES,
                pieces: vec![Piece::Str("-1*"), Piece::Expr(single.clone(), ATOM)],
            };
        }
        // `-(--a)`: Mathematica's `---a` reads as `--(-a)`. (`-(-a)` gets
        // its parentheses from precedence too.)
        if first_char_of(&layout(single)) == Some('-') {
            return parenthesized_minus(single.clone());
        }
        return Layout {
            prec: MINUS,
            pieces: vec![Piece::Str("-"), Piece::Expr(single.clone(), MINUS + 1)],
        };
    }
    // Deviation 12 reads `-a*b` back as `Times[-1, a, b]`, so no
    // parentheses unless the product starts with a number or sign.
    // Mathematica also writes `-((1 + 2*I)*a)` and `-(I*a)`.
    let product = Expr::normal(system::Times, rest.iter().cloned());
    let inner = layout(&product);
    if matches!(first_char_of(&inner), Some('0'..='9' | '-'))
        || rest[0].as_number().is_some_and(Number::is_complex)
    {
        return parenthesized_minus(product);
    }
    let mut pieces = vec![Piece::Str("-")];
    pieces.extend(inner.pieces);
    Layout {
        prec: inner.prec.min(MINUS),
        pieces,
    }
}

fn parenthesized_minus(e: Expr) -> Layout {
    Layout {
        prec: MINUS,
        pieces: vec![Piece::Str("-("), Piece::Expr(e, 0), Piece::Str(")")],
    }
}

/// Pushes the pieces of `layout`, in parentheses if it binds less tightly
/// than `min`.
fn push_layout(pieces: &mut Vec<Piece>, layout: Layout, min: u16) {
    let parens = layout.prec < min;
    if parens {
        pieces.push(Piece::Str("("));
    }
    pieces.extend(layout.pieces);
    if parens {
        pieces.push(Piece::Str(")"));
    }
}

/// `a*b`, or `(a*b)/(c*d)` when some factors are denominators: powers with
/// a negative exponent, and the denominators of rationals.
fn quotient(factors: &[Expr]) -> Layout {
    let mut num = Vec::new();
    let mut den = Vec::new();
    for f in factors {
        if let Some(q) = f.as_number().and_then(Number::as_rational) {
            if !q.numer().is_one() {
                num.push(Expr::number(q.numer().clone()));
            }
            den.push(Expr::number(q.denom().clone()));
        } else if let Some(d) = denominator(f) {
            den.push(d);
        } else {
            num.push(f.clone());
        }
    }
    let mut pieces = Vec::new();
    if den.is_empty() {
        sequence(&mut pieces, &num, "*", TIMES + 1);
        return Layout {
            prec: TIMES,
            pieces,
        };
    }
    match num.as_slice() {
        [] => pieces.push(Piece::Str("1")),
        [single] => pieces.push(Piece::Expr(single.clone(), DIVIDE + 1)),
        _ => {
            pieces.push(Piece::Str("("));
            sequence(&mut pieces, &num, "*", TIMES + 1);
            pieces.push(Piece::Str(")"));
        }
    }
    pieces.push(Piece::Str("/"));
    match den.as_slice() {
        // Mathematica writes `b/(-a)`.
        [single] => pieces.push(Piece::Expr(single.clone(), MINUS + 1)),
        _ => {
            pieces.push(Piece::Str("("));
            sequence(&mut pieces, &den, "*", TIMES + 1);
            pieces.push(Piece::Str(")"));
        }
    }
    Layout {
        prec: DIVIDE,
        pieces,
    }
}

/// What `f` puts in a denominator, if it is a power with a negative
/// exponent: `x` for `x^-1`, `x^2` for `x^-2`, `x^n` for `x^(-n)`.
fn denominator(f: &Expr) -> Option<Expr> {
    if !f.has_head(system::Power) {
        return None;
    }
    let [base, exponent] = f.args() else {
        return None;
    };
    let negated = if let Some(n) = exponent.as_number() {
        n.is_negative().then(|| Expr::number(-n))?
    } else if exponent.has_head(system::Times) {
        negate_product(&flatten(system::Times, exponent.args()))?
    } else {
        return None;
    };
    Some(if negated.as_number().is_some_and(is_integer_one) {
        base.clone()
    } else {
        Expr::normal(system::Power, [base.clone(), negated])
    })
}

/// `a^b`, `Sqrt[x]` and `1/Sqrt[x]`.
fn power(args: &[Expr]) -> Option<Layout> {
    let [base, exponent] = args else {
        return None;
    };
    if let Some(q) = exponent.as_number().and_then(Number::as_rational)
        && q.denom().to_i64() == Some(2)
    {
        let sqrt = |prefix| Layout {
            prec: if prefix == "1/" { DIVIDE } else { CALL },
            pieces: vec![
                Piece::Str(prefix),
                Piece::Symbol(system::Sqrt),
                Piece::Str("["),
                Piece::Expr(base.clone(), 0),
                Piece::Str("]"),
            ],
        };
        match q.numer().to_i64() {
            Some(1) => return Some(sqrt("")),
            Some(-1) => return Some(sqrt("1/")),
            _ => {}
        }
    }
    Some(binary(base, "^", exponent, POWER, POWER + 1, POWER))
}

// --- Other forms --------------------------------------------------------------

/// `e[[i, j]]`, written `e[[i,j]]` as Mathematica does.
fn part(args: &[Expr]) -> Option<Layout> {
    let (e, parts) = args.split_first()?;
    let mut pieces = vec![Piece::Expr(e.clone(), HEAD), Piece::Str("[[")];
    sequence(&mut pieces, parts, ",", 0);
    pieces.push(Piece::Str("]]"));
    Some(Layout { prec: CALL, pieces })
}

/// `a; b`, and `a;` for `CompoundExpression[a, Null]`.
fn compound(args: &[Expr]) -> Option<Layout> {
    let (first, rest) = args.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let mut pieces = vec![Piece::Expr(first.clone(), COMPOUND + 1)];
    for (i, arg) in rest.iter().enumerate() {
        if i + 1 == rest.len() && arg.is_symbol(system::Null) {
            pieces.push(Piece::Str(";"));
        } else {
            pieces.push(Piece::Str("; "));
            pieces.push(Piece::Expr(arg.clone(), COMPOUND + 1));
        }
    }
    Some(Layout {
        prec: COMPOUND,
        pieces,
    })
}

/// `f::tag` and `f::tag::lang`; a tag that is not a name is quoted.
fn message_name(args: &[Expr]) -> Option<Layout> {
    let (f, tags) = args.split_first()?;
    let f = f.as_symbol()?;
    if !(1..=2).contains(&tags.len()) {
        return None;
    }
    let mut pieces = vec![Piece::Symbol(f)];
    for tag in tags {
        let tag = tag.as_str()?;
        pieces.push(Piece::Str("::"));
        pieces.push(Piece::Text(if is_name(tag) {
            tag.to_owned()
        } else {
            string_text(tag)
        }));
    }
    Some(Layout {
        prec: MESSAGE,
        pieces,
    })
}

/// Whether `s` reads back as itself after `::` or `#`: ASCII letters,
/// digits and `$`, not starting with a digit.
fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '$')
}

/// `_`, `__h`, `___`: the pieces of a blank, if it is one that has a
/// short form.
fn blank(head: SymbolId, args: &[Expr]) -> Option<Vec<Piece>> {
    let underscores = match head {
        system::Blank => "_",
        system::BlankSequence => "__",
        system::BlankNullSequence => "___",
        _ => return None,
    };
    let mut pieces = vec![Piece::Str(underscores)];
    match args {
        [] => {}
        [h] => pieces.push(Piece::Symbol(h.as_symbol()?)),
        _ => return None,
    }
    Some(pieces)
}

/// The pieces of `e` if it is a blank with a short form.
fn blank_of(e: &Expr) -> Option<Vec<Piece>> {
    let ExprKind::Normal { head, args } = e.kind() else {
        return None;
    };
    blank(head.as_symbol()?, args)
}

/// `x_h`, or `x:p`.
fn pattern(args: &[Expr]) -> Option<Layout> {
    let [name, p] = args else {
        return None;
    };
    let mut pieces = vec![Piece::Symbol(name.as_symbol()?)];
    match blank_of(p) {
        Some(blank) => pieces.extend(blank),
        None => {
            pieces.push(Piece::Str(":"));
            pieces.push(Piece::Expr(p.clone(), PATTERN + 1));
        }
    }
    Some(Layout {
        prec: PATTERN,
        pieces,
    })
}

/// `x_.` and `_.`; `x_:d`, `_h:d` and `x:p:d`.
fn optional(args: &[Expr]) -> Option<Layout> {
    let pieces = match args {
        [p] => {
            // Only a blank without a head has the form `_.`.
            let bare = |e: &Expr| e.has_head(system::Blank) && e.args().is_empty();
            if bare(p) {
                vec![Piece::Str("_.")]
            } else if p.has_head(system::Pattern)
                && let [name, b] = p.args()
                && bare(b)
            {
                vec![Piece::Symbol(name.as_symbol()?), Piece::Str("_.")]
            } else {
                return None;
            }
        }
        [p, default] => {
            let named = p.has_head(system::Pattern)
                && p.args().len() == 2
                && p.args()[0].as_symbol().is_some();
            if !named && blank_of(p).is_none() {
                return None;
            }
            vec![
                Piece::Expr(p.clone(), OPTIONAL + 1),
                Piece::Str(":"),
                Piece::Expr(default.clone(), OPTIONAL + 1),
            ]
        }
        _ => return None,
    };
    Some(Layout {
        prec: OPTIONAL,
        pieces,
    })
}

/// `#1`, `#name`, `##2`.
fn slot(head: SymbolId, args: &[Expr]) -> Option<Layout> {
    let [arg] = args else {
        return None;
    };
    let hashes = if head == system::Slot { "#" } else { "##" };
    let text = if let Some(n) = arg.as_number().and_then(Number::as_integer) {
        (!n.is_negative()).then(|| format!("{hashes}{n}"))?
    } else {
        // Mathematica writes `##a`, which reads as `##1*a`.
        let name = arg
            .as_str()
            .filter(|s| head == system::Slot && is_name(s))?;
        format!("#{name}")
    };
    Some(Layout::atom(Piece::Text(text)))
}

/// `%`, `%%`, `%%%` for `Out[]`, `Out[-1]`, `Out[-2]`, `Out[-3]`.
fn out(args: &[Expr]) -> Option<Layout> {
    let count = match args {
        [] => 1,
        [n] => {
            let n = n.as_number()?.as_integer()?.to_i64()?;
            usize::try_from(n.checked_neg()?).ok().filter(|&k| k >= 1)?
        }
        _ => return None,
    };
    Some(Layout::atom(Piece::Text("%".repeat(count))))
}

/// `p..` and `p...`. As Mathematica does, a number goes in parentheses
/// (`1...` would read as `1` and `...`), but not a complex number
/// (`1 + 2*I..`, `I/2..`), and a blank is followed by a space (`_..` would
/// start with `_.`).
fn repeated(head: SymbolId, p: &Expr) -> Layout {
    let op = if head == system::Repeated {
        ".."
    } else {
        "..."
    };
    let pieces = if p.as_number().is_some_and(|n| !n.is_complex()) {
        vec![
            Piece::Str("("),
            Piece::Expr(p.clone(), 0),
            Piece::Str(")"),
            Piece::Str(op),
        ]
    } else if blank_of(p).is_some() && p.args().is_empty() {
        vec![
            Piece::Expr(p.clone(), ATOM),
            Piece::Str(" "),
            Piece::Str(op),
        ]
    } else {
        let mut operand = Layout {
            prec: ATOM,
            pieces: vec![Piece::Expr(p.clone(), REPEATED + 1)],
        };
        // `a . 1. ..`: Mathematica's `a . 1...` reads as `RepeatedNull`.
        if last_char_of(&operand) == Some('.') {
            operand.pieces.push(Piece::Str(" "));
        }
        operand.pieces.push(Piece::Str(op));
        operand.pieces
    };
    Layout {
        prec: REPEATED,
        pieces,
    }
}

fn string_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    write_string(&mut out, s).expect("writing to a String");
    out
}

/// The first character `layout` writes (`'a'` for any symbol), or `'('` if
/// it starts with a parenthesis.
fn first_char_of(layout: &Layout) -> Option<char> {
    edge_char(layout, End::First)
}

/// The last character `layout` writes (`'a'` for any symbol), or `')'` if
/// it ends with a parenthesis.
fn last_char_of(layout: &Layout) -> Option<char> {
    edge_char(layout, End::Last)
}

#[derive(Clone, Copy)]
enum End {
    First,
    Last,
}

fn edge(pieces: &[Piece], end: End) -> Option<&Piece> {
    match end {
        End::First => pieces.first(),
        End::Last => pieces.last(),
    }
}

fn edge_char(layout: &Layout, end: End) -> Option<char> {
    let edge_of = |s: &str| match end {
        End::First => s.chars().next(),
        End::Last => s.chars().next_back(),
    };
    let mut piece = edge(&layout.pieces, end)?;
    // The layout looked into further down, alive while `piece` borrows it.
    let mut inner: Option<Layout> = None;
    loop {
        let (e, min) = match piece {
            Piece::Str(s) => return edge_of(s),
            Piece::Text(s) => return edge_of(s),
            // A symbol's name neither starts with a digit or a sign nor
            // ends with a dot.
            Piece::Symbol(_) => return Some('a'),
            Piece::Expr(e, min) => (e.clone(), *min),
        };
        let next = inner.insert(self::layout(&e));
        if next.prec < min {
            return Some(match end {
                End::First => '(',
                End::Last => ')',
            });
        }
        piece = edge(&next.pieces, end)?;
    }
}
