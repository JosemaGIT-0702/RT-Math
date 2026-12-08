// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Error types shared by all number types.

use core::cmp::Ordering;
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
    /// A result too large to exist in memory at all, such as `2^(2^70)`,
    /// where Mathematica returns `Overflow[]`. This is a physical limit, not
    /// a policy: limits on result size are the evaluator's job.
    Overflow,
    /// A nonzero result too small to exist as a number at all, such as a big
    /// real below `2^(-2^63)`, where Mathematica returns `Underflow[]`.
    Underflow,
}

impl fmt::Display for NumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NumError::DivisionByZero => "division by zero",
            NumError::Indeterminate => "indeterminate result",
            NumError::Overflow => "result too large to represent",
            NumError::Underflow => "result too small to represent",
        })
    }
}

impl std::error::Error for NumError {}

// The checks below are the single source of the rules they enforce. Every
// number type calls them, so a rule cannot drift between types.
impl NumError {
    /// Checks a division `a/d`, given which operands are 0: `x/0` is a
    /// division by zero, and `0/0` has no defined value.
    pub(crate) fn check_division(
        dividend_is_zero: bool,
        divisor_is_zero: bool,
    ) -> Result<(), NumError> {
        match (divisor_is_zero, dividend_is_zero) {
            (false, _) => Ok(()),
            (true, true) => Err(NumError::Indeterminate),
            (true, false) => Err(NumError::DivisionByZero),
        }
    }

    /// Checks a power `b^e`, given whether the base is 0 and the sign of the
    /// exponent: `0^0` has no defined value, and a negative power of 0 is a
    /// division by zero (`0^-n = 1/0^n`). Every other power is defined.
    pub(crate) fn check_power(base_is_zero: bool, exponent_sign: Ordering) -> Result<(), NumError> {
        match (base_is_zero, exponent_sign) {
            (true, Ordering::Equal) => Err(NumError::Indeterminate),
            (true, Ordering::Less) => Err(NumError::DivisionByZero),
            _ => Ok(()),
        }
    }
}

/// A modulus that cannot be used: for a prime field ([`PrimeField::new`]),
/// Chinese remainders ([`Integer::chinese_remainder`]) or rational
/// reconstruction ([`Rational::reconstruct`]).
///
/// [`PrimeField::new`]: crate::PrimeField::new
/// [`Integer::chinese_remainder`]: crate::Integer::chinese_remainder
/// [`Rational::reconstruct`]: crate::Rational::reconstruct
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ModulusError {
    /// A prime field's modulus is not a prime, as in `FiniteField[6]`.
    NotPrime,
    /// A prime field's modulus is not below `2^63`. Mathematica accepts
    /// primes of any size; here elements must fit in a machine word.
    TooLarge,
    /// A modulus is 0 or negative, as in `ChineseRemainder[{1, 2}, {0, 3}]`.
    NotPositive,
    /// A rational reconstruction modulo 1 or 2. A fraction `a/b` is
    /// reconstructed only when `2 max(|a|, b)^2 < m`, and below 3 not even
    /// `0/1` qualifies.
    TooSmall,
    /// Chinese remainders of no residues at all, as in
    /// `ChineseRemainder[{}, {}]`.
    NoModuli,
}

impl fmt::Display for ModulusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ModulusError::NotPrime => "modulus is not a prime",
            ModulusError::TooLarge => "modulus is not below 2^63",
            ModulusError::NotPositive => "modulus is not positive",
            ModulusError::TooSmall => {
                "modulus is below 3, too small to reconstruct any fraction \
                 (a/b needs 2 max(|a|, b)^2 < modulus)"
            }
            ModulusError::NoModuli => "no moduli given",
        })
    }
}

impl std::error::Error for ModulusError {}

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
    /// A precision mark that is not a positive decimal number, as in
    /// ``1.5`0`` or ``1.5`x``. Accuracy marks (```1.5``30```) are not
    /// supported yet either: they come with ball arithmetic (Phase 3).
    InvalidPrecision,
    /// A real whose magnitude lies beyond the range of big reals (about
    /// `2^(±2^63)`), such as `1.*^(10^30)`, where Mathematica returns
    /// `Overflow[]` or `Underflow[]`.
    OutOfRange,
}

impl fmt::Display for ParseNumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseNumberError::Empty => f.write_str("no digits"),
            ParseNumberError::InvalidDigit => f.write_str("invalid digit"),
            ParseNumberError::InvalidRadix(r) => {
                write!(f, "base {r} is not between 2 and 36")
            }
            ParseNumberError::InvalidPrecision => f.write_str("invalid precision mark"),
            ParseNumberError::OutOfRange => f.write_str("number out of range"),
        }
    }
}

impl std::error::Error for ParseNumberError {}

impl ParseNumberError {
    /// Checks a base for reading or writing numbers: 2 to 36, as in `16^^ff`.
    pub(crate) fn check_radix(radix: u32) -> Result<(), ParseNumberError> {
        if (2..=36).contains(&radix) {
            Ok(())
        } else {
            Err(ParseNumberError::InvalidRadix(radix))
        }
    }

    /// Checks a run of digits in base `radix`: at least one, and nothing but
    /// digits. Separators such as `_` are rejected even where a backend would
    /// accept them.
    pub(crate) fn check_digits(digits: &str, radix: u32) -> Result<(), ParseNumberError> {
        if digits.is_empty() {
            Err(ParseNumberError::Empty)
        } else if digits.chars().all(|c| c.is_digit(radix)) {
            Ok(())
        } else {
            Err(ParseNumberError::InvalidDigit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_rule() {
        let check = NumError::check_division;
        assert_eq!(check(false, false), Ok(())); // 1/2
        assert_eq!(check(true, false), Ok(())); // 0/2
        assert_eq!(check(false, true), Err(NumError::DivisionByZero)); // 1/0
        assert_eq!(check(true, true), Err(NumError::Indeterminate)); // 0/0
    }

    #[test]
    fn power_rule() {
        use Ordering::{Equal, Greater, Less};
        let check = NumError::check_power;
        assert_eq!(check(false, Less), Ok(())); // 2^-1
        assert_eq!(check(false, Equal), Ok(())); // 2^0
        assert_eq!(check(true, Greater), Ok(())); // 0^2
        assert_eq!(check(true, Equal), Err(NumError::Indeterminate)); // 0^0
        assert_eq!(check(true, Less), Err(NumError::DivisionByZero)); // 0^-1
    }

    #[test]
    fn radix_rule() {
        let check = ParseNumberError::check_radix;
        assert_eq!(check(2), Ok(()));
        assert_eq!(check(36), Ok(()));
        assert_eq!(check(1), Err(ParseNumberError::InvalidRadix(1)));
        assert_eq!(check(37), Err(ParseNumberError::InvalidRadix(37)));
    }

    #[test]
    fn digits_rule() {
        let check = ParseNumberError::check_digits;
        assert_eq!(check("019", 10), Ok(()));
        assert_eq!(check("fF", 16), Ok(()));
        assert_eq!(check("", 10), Err(ParseNumberError::Empty));
        assert_eq!(check("2", 2), Err(ParseNumberError::InvalidDigit));
        assert_eq!(check("1_0", 10), Err(ParseNumberError::InvalidDigit));
        assert_eq!(check("-1", 10), Err(ParseNumberError::InvalidDigit));
    }
}
