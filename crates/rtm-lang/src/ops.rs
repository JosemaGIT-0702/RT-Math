// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The operator table: how tightly each operator binds and what it builds.
//!
//! Binding powers are Mathematica's `Precedence` values times ten, so that
//! operators Mathematica gives the same value but groups differently can
//! be told apart:
//!
//! - `===` and `=!=` bind less tightly than `==` (`a === b == c` is
//!   `SameQ[a, Equal[b, c]]`) and more tightly than `∈` (precedence 250):
//!   2895 instead of 2900.
//! - `||` binds less tightly than `&&`: 2140 instead of 2150.
//! - `|->` has no `Precedence` in Mathematica; it groups like `=` (400).
//! - `∂_x f` (`D[f, x]`) is RT-Math's plain-text form of Mathematica's 2D
//!   `∂` with a subscript, which has no linear form there. It binds as
//!   the 2D form does (`Precedence[PartialD]`, 550): `∂_x f^2` is
//!   `D[f^2, x]`, `∂_x f g` is `D[f, x] g`.
//! - `'` binds more tightly than `!` and less tightly than `/@`, `~f~` and
//!   `@` (`f@x'` is `Derivative[1][f[x]]`): 6150, although its
//!   `Precedence` is 670.
//!
//! Every entry has a test checked against Mathematica (`ops/tests.rs`).

use rtm_core::{SymbolId, system};

use crate::lexer::Op;

#[cfg(test)]
mod tests;

/// How an operator takes its operands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// Before its operand: `-x`, `!x`.
    Prefix,
    /// After its operand: `x!`.
    Postfix,
    /// Groups to the left: `a / b / c` is `(a / b) / c`.
    Left,
    /// Groups to the right: `a ^ b ^ c` is `a ^ (b ^ c)`.
    Right,
    /// A run of the same operator gives one expression: `a + b + c` is
    /// `Plus[a, b, c]`. `+` and `-` count as the same operator, and so do
    /// `*` and juxtaposition.
    Flat,
    /// A run of comparisons gives one expression: `a < b < c` is
    /// `Less[a, b, c]` and `a < b <= c` is
    /// `Inequality[a, Less, b, LessEqual, c]`.
    Chain,
}

/// One row of the table.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OpInfo {
    /// The token.
    pub op: Op,
    /// How it takes its operands.
    pub form: Form,
    /// Binding power: higher binds more tightly.
    pub power: u16,
    /// The head it builds. A few operators build more than a head; the
    /// parser handles those (`-`, `/`, prefix `+` and `!!`).
    pub head: SymbolId,
}

/// Binding power of applying `f[x]`: above every operator.
pub(crate) const CALL: u16 = 10_000;
/// Binding power of `*` and juxtaposition (`a b`).
pub(crate) const TIMES: u16 = 4000;
/// Binding power of `+` and `-` between operands.
pub(crate) const PLUS: u16 = 3100;
/// Binding power of prefix `-` and `+`.
pub(crate) const SIGN: u16 = 4800;
/// Binding power of comparisons.
pub(crate) const COMPARE: u16 = 2900;
/// Binding power of `sym:p` (`Pattern`).
pub(crate) const PATTERN: u16 = 1500;
/// Binding power of `p:d` (`Optional`).
pub(crate) const OPTIONAL: u16 = 1400;
/// Binding power of `=` and the other assignments.
pub(crate) const SET: u16 = 400;
/// Binding power of `++` and `--`.
pub(crate) const INCREMENT: u16 = 6600;
/// Binding power of `∂_x`.
pub(crate) const PARTIAL_D: u16 = 5500;
/// Binding power of `;;`.
pub(crate) const SPAN: u16 = 3050;

const fn row(op: Op, form: Form, power: u16, head: SymbolId) -> OpInfo {
    OpInfo {
        op,
        form,
        power,
        head,
    }
}

/// Operators that come before their operand.
pub(crate) const PREFIX: &[OpInfo] = &[
    // `-x` is `Times[-1, x]`, with the sign folding of deviation 12.
    row(Op::Minus, Form::Prefix, SIGN, system::Times),
    // `+x` is `Plus[x]`, except as a term of a sum: `a + +b`.
    row(Op::Plus, Form::Prefix, SIGN, system::Plus),
    row(Op::Bang, Form::Prefix, 2300, system::Not),
    // `!!x` is `Not[Not[x]]`.
    row(Op::BangBang, Form::Prefix, 2300, system::Not),
    row(Op::PlusPlus, Form::Prefix, INCREMENT, system::PreIncrement),
    row(
        Op::MinusMinus,
        Form::Prefix,
        INCREMENT,
        system::PreDecrement,
    ),
    // `<<file` is `Get["file"]`, the file name read as written.
    row(Op::LessLess, Form::Prefix, 7200, system::Get),
    // `;;b` is `Span[1, b]`.
    row(Op::SemiSemi, Form::Prefix, SPAN, system::Span),
    // `∂_x f` is `D[f, x]`; `∂_{x, y} f` is `D[f, x, y]`.
    row(Op::PartialD, Form::Prefix, PARTIAL_D, system::D),
];

/// Operators that come after or between their operands, most tightly
/// binding first. Juxtaposition (`a b`) binds like `*`.
///
/// `sym:p` (`Pattern`) and `p:d` (`Optional`) are not here: the parser
/// reads them as part of the symbol or blank before the `:`.
pub(crate) const INFIX: &[OpInfo] = &[
    // `f::tag` is `MessageName[f, "tag"]`.
    row(Op::ColonColon, Form::Flat, 7500, system::MessageName),
    // `p?f` is `PatternTest[p, f]`. Its right operand is a single atom or
    // bracketed expression: `x_?f[#]` is `PatternTest[x_, f][#]`.
    row(Op::Question, Form::Left, 6800, system::PatternTest),
    row(Op::PlusPlus, Form::Postfix, INCREMENT, system::Increment),
    row(Op::MinusMinus, Form::Postfix, INCREMENT, system::Decrement),
    row(Op::AtStar, Form::Flat, 6500, system::Composition),
    row(Op::SlashStar, Form::Flat, 6480, system::RightComposition),
    // `f @ x` is `f[x]`.
    row(Op::At, Form::Right, 6400, system::Null),
    // `a ~f~ b` is `f[a, b]`.
    row(Op::Tilde, Form::Left, 6300, system::Null),
    row(Op::SlashAt, Form::Right, 6200, system::Map),
    row(Op::SlashSlashAt, Form::Right, 6200, system::MapAll),
    row(Op::AtAt, Form::Right, 6200, system::Apply),
    row(Op::AtAtAt, Form::Right, 6200, system::MapApply),
    // `f'` is `Derivative[1][f]`, `f''` is `Derivative[2][f]`.
    row(Op::Quote, Form::Postfix, 6150, system::Derivative),
    row(Op::Bang, Form::Postfix, 6100, system::Factorial),
    row(Op::BangBang, Form::Postfix, 6100, system::Factorial2),
    row(Op::LessGreater, Form::Flat, 6000, system::StringJoin),
    row(Op::Caret, Form::Right, 5900, system::Power),
    row(
        Op::StarStar,
        Form::Flat,
        5100,
        system::NonCommutativeMultiply,
    ),
    row(Op::Dot, Form::Flat, 4900, system::Dot),
    // `a / b` is `Times[a, Power[b, -1]]`.
    row(Op::Slash, Form::Left, 4700, system::Times),
    row(Op::Star, Form::Flat, TIMES, system::Times),
    row(Op::Plus, Form::Flat, PLUS, system::Plus),
    // `a - b` is `Plus[a, Times[-1, b]]`, with the sign folding of
    // deviation 12.
    row(Op::Minus, Form::Flat, PLUS, system::Plus),
    // `a ;; b ;; c` is `Span[a, b, c]`; a part left out is `All` (or 1
    // before the first `;;`).
    row(Op::SemiSemi, Form::Left, SPAN, system::Span),
    row(Op::EqualEqual, Form::Chain, COMPARE, system::Equal),
    row(Op::BangEqual, Form::Chain, COMPARE, system::Unequal),
    row(Op::Less, Form::Chain, COMPARE, system::Less),
    row(Op::LessEqual, Form::Chain, COMPARE, system::LessEqual),
    row(Op::Greater, Form::Chain, COMPARE, system::Greater),
    row(Op::GreaterEqual, Form::Chain, COMPARE, system::GreaterEqual),
    row(Op::EqualEqualEqual, Form::Flat, 2895, system::SameQ),
    row(Op::EqualBangEqual, Form::Flat, 2895, system::UnsameQ),
    row(Op::Element, Form::Flat, 2500, system::Element),
    row(Op::AmpAmp, Form::Flat, 2150, system::And),
    row(Op::BarBar, Form::Flat, 2140, system::Or),
    row(Op::DotDot, Form::Postfix, 1700, system::Repeated),
    row(Op::DotDotDot, Form::Postfix, 1700, system::RepeatedNull),
    row(Op::Bar, Form::Flat, 1600, system::Alternatives),
    row(Op::TildeTilde, Form::Flat, 1350, system::StringExpression),
    row(Op::SlashSemi, Form::Left, 1300, system::Condition),
    row(Op::LessMinusGreater, Form::Right, 1250, system::TwoWayRule),
    row(Op::MinusGreater, Form::Right, 1200, system::Rule),
    row(Op::Rule, Form::Right, 1200, system::Rule),
    row(Op::ColonGreater, Form::Right, 1200, system::RuleDelayed),
    row(Op::RuleDelayed, Form::Right, 1200, system::RuleDelayed),
    row(Op::SlashDot, Form::Left, 1100, system::ReplaceAll),
    row(Op::SlashSlashDot, Form::Left, 1100, system::ReplaceRepeated),
    row(Op::PlusEqual, Form::Right, 1000, system::AddTo),
    row(Op::MinusEqual, Form::Right, 1000, system::SubtractFrom),
    row(Op::StarEqual, Form::Right, 1000, system::TimesBy),
    row(Op::SlashEqual, Form::Right, 1000, system::DivideBy),
    row(Op::SlashSlashEqual, Form::Right, 1000, system::ApplyTo),
    row(Op::Amp, Form::Postfix, 900, system::Function),
    // `x // f` is `f[x]`.
    row(Op::SlashSlash, Form::Left, 700, system::Null),
    row(Op::Equal, Form::Right, SET, system::Set),
    row(Op::ColonEqual, Form::Right, SET, system::SetDelayed),
    row(Op::CaretEqual, Form::Right, SET, system::UpSet),
    row(Op::CaretColonEqual, Form::Right, SET, system::UpSetDelayed),
    row(Op::EqualDot, Form::Postfix, SET, system::Unset),
    // `f /: lhs = rhs` is `TagSet[f, lhs, rhs]`; also `:=` and `=.`.
    row(Op::SlashColon, Form::Left, SET, system::TagSet),
    // `x |-> body` is `Function[x, body]`. Mathematica gives it no
    // `Precedence`; it groups like `=` (`a = x |-> b = c` is
    // `Set[a, Function[x, Set[b, c]]]`).
    row(Op::BarMinusGreater, Form::Right, SET, system::Function),
    // `x >> file` is `Put[x, "file"]`; `x >> a >> b` is an error.
    row(Op::GreaterGreater, Form::Left, 300, system::Put),
    row(
        Op::GreaterGreaterGreater,
        Form::Left,
        300,
        system::PutAppend,
    ),
    // `a; b` is `CompoundExpression[a, b]`; a part left out is `Null`.
    row(Op::Semi, Form::Flat, 100, system::CompoundExpression),
];

/// The prefix meaning of `op`.
pub(crate) fn prefix(op: Op) -> Option<&'static OpInfo> {
    PREFIX_ROWS[op as usize].map(|i| &PREFIX[usize::from(i)])
}

/// The postfix or infix meaning of `op`.
pub(crate) fn infix(op: Op) -> Option<&'static OpInfo> {
    INFIX_ROWS[op as usize].map(|i| &INFIX[usize::from(i)])
}

/// For each operator, its row in [`PREFIX`] or [`INFIX`]: the parser looks
/// operators up several times per token, so a scan of the table showed in
/// profiles.
static PREFIX_ROWS: [Option<u8>; Op::ALL.len()] = rows(PREFIX);
static INFIX_ROWS: [Option<u8>; Op::ALL.len()] = rows(INFIX);

/// The row of each operator in `table`, the first if there are several.
const fn rows(table: &[OpInfo]) -> [Option<u8>; Op::ALL.len()] {
    assert!(table.len() <= u8::MAX as usize);
    let mut rows = [None; Op::ALL.len()];
    let mut i = table.len();
    // Backwards, so that the first row of an operator is the one kept.
    while i > 0 {
        i -= 1;
        rows[table[i].op as usize] = Some(i as u8);
    }
    rows
}

/// Whether `a` and `b` continue the same run of a `Flat` or `Chain`
/// operator.
pub(crate) fn same_run(a: &OpInfo, b: &OpInfo) -> bool {
    match a.form {
        Form::Chain => b.form == Form::Chain,
        Form::Flat => a.head == b.head && b.form == Form::Flat,
        _ => false,
    }
}
