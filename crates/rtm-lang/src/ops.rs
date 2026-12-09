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
];

/// Operators that come after or between their operands, most tightly
/// binding first. Juxtaposition (`a b`) binds like `*`.
pub(crate) const INFIX: &[OpInfo] = &[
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
    row(Op::EqualEqual, Form::Chain, COMPARE, system::Equal),
    row(Op::BangEqual, Form::Chain, COMPARE, system::Unequal),
    row(Op::Less, Form::Chain, COMPARE, system::Less),
    row(Op::LessEqual, Form::Chain, COMPARE, system::LessEqual),
    row(Op::Greater, Form::Chain, COMPARE, system::Greater),
    row(Op::GreaterEqual, Form::Chain, COMPARE, system::GreaterEqual),
    row(Op::EqualEqualEqual, Form::Flat, 2895, system::SameQ),
    row(Op::EqualBangEqual, Form::Flat, 2895, system::UnsameQ),
    row(Op::AmpAmp, Form::Flat, 2150, system::And),
    row(Op::BarBar, Form::Flat, 2140, system::Or),
];

/// The prefix meaning of `op`.
pub(crate) fn prefix(op: Op) -> Option<&'static OpInfo> {
    PREFIX.iter().find(|row| row.op == op)
}

/// The postfix or infix meaning of `op`.
pub(crate) fn infix(op: Op) -> Option<&'static OpInfo> {
    INFIX.iter().find(|row| row.op == op)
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
