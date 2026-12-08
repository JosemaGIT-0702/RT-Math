// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Error types shared by all number types.

use core::fmt;

/// An operation whose mathematical result is undefined.
///
/// `rtm-num` knows nothing about expressions, so it reports these as errors.
/// The evaluator turns them into a `Failure[...]` (RFC 0002, deviation 4),
/// where Mathematica would return `ComplexInfinity` or `Indeterminate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NumError {
    /// Division by zero with a nonzero dividend, such as `1/0` or
    /// `Mod[1, 0]`. The result would be an infinity of unknown direction.
    DivisionByZero,
    /// A result with no defined value, such as `0/0` or `0^0`.
    Indeterminate,
}

impl fmt::Display for NumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NumError::DivisionByZero => "division by zero",
            NumError::Indeterminate => "indeterminate result",
        })
    }
}

impl std::error::Error for NumError {}

/// The text could not be read as a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParseNumberError {
    /// No digits, as in `""` or `"-"`.
    Empty,
    /// A character that is not a digit in the given base. Signs are allowed
    /// only at the start, and separators such as `_` or spaces never are.
    InvalidDigit,
    /// A base outside `2..=36`.
    InvalidRadix(u32),
}

impl fmt::Display for ParseNumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseNumberError::Empty => f.write_str("no digits"),
            ParseNumberError::InvalidDigit => f.write_str("invalid digit"),
            ParseNumberError::InvalidRadix(r) => {
                write!(f, "base {r} is not between 2 and 36")
            }
        }
    }
}

impl std::error::Error for ParseNumberError {}
