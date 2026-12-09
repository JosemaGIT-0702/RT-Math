// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading and writing reals as text, in the notation of Mathematica's
//! `InputForm`: `1.5`, ``1.5`30``, `1.5*^-7`, ``1.5`30.*^10``.

use core::fmt;
use core::num::NonZeroU32;
use core::str::FromStr;
use std::f64::consts::{LOG2_10, LOG10_2};

use dashu_int::UBig;
use dashu_int::ops::{BitTest, PowerOfTwo};

use super::scale::{self, Dyadic, EXACT_LIMIT, IntRule, Power};
use super::{Mid, Precision, Real, Repr, negated, with_precision};
use crate::error::ParseNumberError;

impl Real {
    /// Reads a real written in base `radix` (2 to 36), as in Mathematica:
    ///
    /// ```text
    /// [sign] digits [. digits] [` [precision]] [*^ [sign] exponent]
    /// ```
    ///
    /// The value is `digits * radix^exponent`, correctly rounded. The base
    /// prefix of `16^^ff.8` is not part of the text: pass `"ff.8"` and 16.
    ///
    /// The precision is chosen as in Mathematica:
    ///
    /// - ``1.5`30``: 30 digits **in base `radix`**, so ``1.8`30`` in base 16
    ///   gets 120 bits. ``1.5` `` alone asks for a machine real.
    /// - No mark: a machine real if the literal has at most
    ///   `floor(53 log_radix 2) + 2` significant digits (17 in base 10; 53 in
    ///   base 2, which Mathematica treats specially). Longer literals give a
    ///   big real with just enough bits for the digits written:
    ///   `1.23456789012345678` (18 digits) gets 57 bits.
    ///
    /// Leading zeros are not significant; trailing zeros are. A machine
    /// literal beyond the range of normal `f64`s gives a big real with 53
    /// bits, like any machine overflow or underflow. Zero is never negative.
    ///
    /// Integers such as `"15"` read as reals; telling `15` from `15.` is the
    /// job of the caller, which knows whether a real was meant.
    ///
    /// # Errors
    ///
    /// - [`ParseNumberError::InvalidRadix`] for a base outside 2 to 36.
    /// - [`ParseNumberError::Empty`] when there are no digits, as in `"."`.
    /// - [`ParseNumberError::InvalidDigit`] for anything else out of place,
    ///   including separators (`1_0.5`), spaces and `e` exponents (`1.5e3`).
    /// - [`ParseNumberError::InvalidPrecision`] for a precision that is not a
    ///   positive decimal number, or an accuracy mark (```1.5``30```).
    /// - [`ParseNumberError::OutOfRange`] for a nonzero value beyond the
    ///   range of big reals, such as `1.*^(10^30)`.
    pub fn from_str_radix(s: &str, radix: u32) -> Result<Real, ParseNumberError> {
        parse(s, radix, EXACT_LIMIT)
    }
}

impl FromStr for Real {
    type Err = ParseNumberError;

    /// Reads a decimal real. See [`Real::from_str_radix`].
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Real::from_str_radix(s, 10)
    }
}

impl fmt::Display for Real {
    /// Writes the real as in Mathematica's `InputForm`, so that reading the
    /// text back gives exactly the same real:
    ///
    /// - Machine reals: the shortest digits that read back as the same
    ///   `f64` (at most 17), as in `0.30000000000000004`.
    /// - Big reals: the shortest digits that read back as the same value at
    ///   the same precision, then the precision in digits, as in
    ///   ``0.333333333333333333333333333333`30.``. Mathematica prints every
    ///   stored digit instead, including some beyond the precision.
    ///
    /// Positional notation is used when the first digit's decimal exponent
    /// is between -5 and 5 (`123456.`, `0.00001`), and `*^` otherwise
    /// (`1.234567*^6`, ``1.5`30.*^-7``).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&to_text(self, EXACT_LIMIT))
    }
}

// --- Reading ---------------------------------------------------------------

/// [`Real::from_str_radix`], with the cost limit of the exact path.
pub(super) fn parse(s: &str, radix: u32, limit: u128) -> Result<Real, ParseNumberError> {
    match radix {
        10 => parse_machine_decimal(s).map_or_else(|| parse_general(s, radix, limit), Ok),
        _ => parse_general(s, radix, limit),
    }
}

/// A decimal machine literal, read by the standard library's correctly
/// rounded `f64` parser: the common case, about 30 times faster than the
/// general path, and without allocating when there is no `*^`.
///
/// `None` leaves the literal to [`parse_general`]: big reals, zeros, errors,
/// and results that are not normal `f64`s, which become big reals there.
/// Both paths round on the `f64` grid, subnormals included, so they agree
/// at the bottom of the normal range too: `2.2250738585072012*^-308`, below
/// the smallest normal `f64`, gives that `f64` on either path, as in
/// Mathematica.
fn parse_machine_decimal(s: &str) -> Option<Real> {
    let b = s.as_bytes();
    let (negative, start) = match b.first() {
        Some(b'-') => (true, 1),
        Some(b'+') => (false, 1),
        _ => (false, 0),
    };
    // One pass over the mantissa: digits with at most one dot. Separate
    // string searches cost more than the f64 parse itself.
    let (mut end, mut digits, mut significant, mut dot) = (start, 0, 0, false);
    while let Some(&c) = b.get(end) {
        match c {
            b'0'..=b'9' => {
                digits += 1;
                // Leading zeros are not significant; trailing zeros are.
                if significant > 0 || c != b'0' {
                    significant += 1;
                }
            }
            b'.' if !dot => dot = true,
            _ => break,
        }
        end += 1;
    }
    if digits == 0 {
        return None;
    }
    let mantissa = &s[start..end];
    let (marked, rest) = match s[end..].strip_prefix('`') {
        Some(rest) => (true, rest),
        None => (false, &s[end..]),
    };
    if !marked && significant > const { machine_digits(10) } {
        return None;
    }
    let v: f64 = match rest.strip_prefix("*^") {
        None if rest.is_empty() => mantissa.parse().ok()?,
        None => return None, // a precision (a big real), or an error
        Some(e) => {
            // A short exponent; longer ones are far out of range anyway.
            let digits = e.strip_prefix('-').unwrap_or(e);
            if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            format!("{mantissa}e{e}").parse().ok()?
        }
    };
    if !v.is_normal() {
        return None;
    }
    Real::from_f64(if negative { -v } else { v })
}

/// [`parse`] without the fast path for decimal machine literals.
pub(super) fn parse_general(s: &str, radix: u32, limit: u128) -> Result<Real, ParseNumberError> {
    ParseNumberError::check_radix(radix)?;
    let (negative, s) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (s, exponent) = match s.split_once("*^") {
        Some((m, e)) => (m, Some(e)),
        None => (s, None),
    };
    let (mantissa, mark) = match s.split_once('`') {
        Some((m, p)) => (m, Some(p)),
        None => (s, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = [whole, fraction].concat();
    ParseNumberError::check_digits(&digits, radix)?;
    let exponent = exponent.map(read_exponent).transpose()?.unwrap_or(Some(0));
    let n = UBig::from_str_radix(&digits, radix).map_err(|_| ParseNumberError::InvalidDigit)?;

    let significant = digits.trim_start_matches('0').len();
    let precision = match mark {
        Some("") => Precision::Machine,
        Some(p) => read_precision(p, radix)?,
        None if significant <= machine_digits(radix) => Precision::Machine,
        None => Precision::Bits(enough_bits(&n).ok_or(ParseNumberError::InvalidPrecision)?),
    };
    if n == UBig::ZERO {
        return Ok(with_precision(Mid::zero(), precision));
    }
    // A nonzero value with |k| >= 2^70 lies far beyond 2^(±2^63).
    let k = exponent
        .and_then(|e| e.checked_sub(fraction.len() as i128))
        .filter(|k| k.unsigned_abs() < 1 << 70)
        .ok_or(ParseNumberError::OutOfRange)?;
    let x = Dyadic { sig: n, exp: 0 };
    let mid = scale::to_bits(&x, &Power::int(radix, k), precision.bits(), limit)
        .map_err(|_| ParseNumberError::OutOfRange)?;
    Ok(with_precision(
        if negative { negated(&mid) } else { mid },
        precision,
    ))
}

/// The exponent after `*^`: `None` if it does not fit in an `i128` (such a
/// value is out of range unless it is 0).
fn read_exponent(e: &str) -> Result<Option<i128>, ParseNumberError> {
    let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
    ParseNumberError::check_digits(digits, 10)?;
    Ok(e.parse().ok())
}

/// The precision after `` ` ``: a positive decimal number of digits in base
/// `radix`, such as `30`, `30.` or `15.9`.
fn read_precision(p: &str, radix: u32) -> Result<Precision, ParseNumberError> {
    let invalid = ParseNumberError::InvalidPrecision;
    let (whole, fraction) = p.split_once('.').unwrap_or((p, ""));
    let digits = [whole, fraction].concat();
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return Err(invalid);
    }
    let digits: f64 = p.parse().map_err(|_| invalid)?;
    bits_for_digits(digits, radix).ok_or(invalid)
}

/// The precision of `digits` digits in base `radix`: `ceil(digits *
/// log2(radix))` bits, exactly as [`Precision::from_digits`] in base 10.
fn bits_for_digits(digits: f64, radix: u32) -> Option<Precision> {
    let log2_radix = match radix {
        10 => LOG2_10,
        _ if radix.is_power_of_two() => f64::from(radix.trailing_zeros()),
        _ => f64::from(radix).log2(),
    };
    super::precision_for_digits(digits, log2_radix)
}

/// The most significant digits a literal in base `radix` can have and still
/// be a machine real, as in Mathematica.
const fn machine_digits(radix: u32) -> usize {
    if radix == 2 {
        return 53;
    }
    // floor(53 log_radix 2) + 2: the largest d with radix^d <= 2^53, plus 2.
    let (mut d, mut power) = (0, 1u64);
    while power * (radix as u64) <= 1 << 53 {
        power *= radix as u64;
        d += 1;
    }
    d + 2
}

/// `ceil(log2(n))` bits for a positive `n`: enough to hold `n` exactly.
/// This is Mathematica's precision `log10(n)` for a long literal, in bits.
fn enough_bits(n: &UBig) -> Option<NonZeroU32> {
    let len = n.bit_len() - usize::from(n.is_power_of_two());
    NonZeroU32::new(u32::try_from(len).ok()?.max(1))
}

// --- Writing ---------------------------------------------------------------

/// `floor(log10(2) * 2^64)`.
const LOG10_2_Q64: i128 = 0x4d10_4d42_7de7_fbcc;

/// The text of [`Display`](fmt::Display), with the cost limit of the exact
/// path.
pub(super) fn to_text(x: &Real, limit: u128) -> String {
    match &x.0 {
        Repr::Machine(v) => machine_text(*v),
        Repr::Big(b) => {
            let precision = precision_text(b.bits);
            if super::mid_signum(&b.mid) == 0 {
                return format!("0.`{precision}");
            }
            let (digits, exp) = shortest_digits(&b.mid, b.bits.get(), limit);
            let negative = super::mid_signum(&b.mid) < 0;
            assemble(negative, &digits, exp, Some(&precision))
        }
    }
}

/// A machine real: the shortest round-trip digits, from the standard
/// library, with ties settled as for big reals.
fn machine_text(v: f64) -> String {
    if v == 0.0 {
        return "0.".to_owned();
    }
    let sci = format!("{:e}", v.abs()); // "d.ddde-k"
    let (mantissa, exp) = sci.split_once('e').expect("`{:e}` writes an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp = exp.parse().expect("`{:e}` writes an integer exponent");
    let digits = even_on_tie(v.abs(), digits, exp);
    assemble(v < 0.0, &digits, exp, None)
}

/// The shortest `digits` of `v > 0` (decimal exponent `exp` for the first),
/// with an exact tie between two shortest decimals settled toward the even
/// one, as Mathematica, Python and the big reals here do. The standard
/// library picks the one away from zero: `838346341159440.25` lies halfway
/// between `...402` and `...403` (16 digits each), and it writes `...403`.
fn even_on_tie(v: f64, digits: String, exp: i128) -> String {
    let d: u64 = digits.parse().expect("at most 17 digits");
    if d.is_multiple_of(2) {
        return digits;
    }
    // v = m * 2^e, m odd; the decimals are d * 10^k.
    let mid = super::exact_f64(v);
    let m = u64::try_from(mid.significand()).expect("53 bits");
    let e = mid.exponent() as i128;
    let k = exp - digits.len() as i128 + 1;
    // A tie: v = (t/2) * 10^k = t * 5^k * 2^(k-1) with t = 2d ± 1, odd.
    let is_tie = |t: u64| {
        let five = 5u64.checked_pow(u32::try_from(k.unsigned_abs()).unwrap_or(u32::MAX));
        let odd_part = match five {
            Some(p) if k >= 0 => t.checked_mul(p),
            Some(p) => t.is_multiple_of(p).then(|| t / p),
            None => None,
        };
        odd_part == Some(m) && e == k - 1
    };
    for (t, neighbour) in [(2 * d - 1, d - 1), (2 * d + 1, d + 1)] {
        let text = neighbour.to_string();
        // The even neighbour also reads back, except perhaps right next to a
        // power of two, where the gap below is half as wide.
        if is_tie(t) && text.len() == digits.len() && format!("{text}e{k}").parse() == Ok(v) {
            return text;
        }
    }
    digits
}

/// The full text of `±0.d1d2... * 10^(exp+1)`, given the significant digits
/// (no leading or trailing zeros) and the decimal exponent of the first.
fn assemble(negative: bool, digits: &str, exp: i128, precision: Option<&str>) -> String {
    let mut s = String::new();
    if negative {
        s.push('-');
    }
    let positional = (-5..=5).contains(&exp);
    if positional && exp >= 0 {
        let whole = exp as usize + 1;
        if digits.len() <= whole {
            s.push_str(digits);
            s.extend(core::iter::repeat_n('0', whole - digits.len()));
            s.push('.');
        } else {
            s.push_str(&digits[..whole]);
            s.push('.');
            s.push_str(&digits[whole..]);
        }
    } else if positional {
        s.push_str("0.");
        s.extend(core::iter::repeat_n('0', (-exp - 1) as usize));
        s.push_str(digits);
    } else {
        s.push_str(&digits[..1]);
        s.push('.');
        s.push_str(&digits[1..]);
    }
    if let Some(p) = precision {
        s.push('`');
        s.push_str(p);
    }
    if !positional {
        s.push_str("*^");
        s.push_str(&exp.to_string());
    }
    s
}

/// The shortest decimal text that reads back as `bits`: an integer if one
/// works (`30.`), otherwise with as few decimals as possible (`15.9` for 53
/// bits). Any `d` in `((bits-1) log10 2, bits log10 2]` reads back as
/// `bits`; that interval is 0.3 wide, so one decimal always suffices.
fn precision_text(bits: NonZeroU32) -> String {
    let top = f64::from(bits.get()) * LOG10_2;
    let reads_back = |text: &str| {
        text.parse()
            .ok()
            .and_then(Precision::from_digits)
            .is_some_and(|p| p == Precision::Bits(bits))
    };
    for decimals in 0..=6 {
        let scale = 10f64.powi(decimals);
        let largest = (top * scale).floor();
        // The largest candidate first: the closest to the exact precision.
        for c in [largest, largest - 1.0, largest + 1.0] {
            if c <= 0.0 {
                continue;
            }
            let mut text = format!("{:.*}", decimals as usize, c / scale);
            if decimals == 0 {
                text.push('.');
            }
            if reads_back(&text) {
                return text;
            }
        }
    }
    unreachable!("one decimal always reads back as {bits} bits")
}

/// The shortest decimal digits that read back as `mid` at `bits` bits, and
/// the decimal exponent of the first. Among several shortest, the closest.
///
/// For `n` digits, the candidates are the two `n`-digit decimals around
/// `|mid|`: no other `n`-digit decimal can read back if neither does. The
/// smallest working `n` is found by bisection, since every `n`-digit decimal
/// is also an `(n+1)`-digit one. `ceil(bits log10 2) + 1` digits always
/// suffice.
fn shortest_digits(mid: &Mid, bits: u32, limit: u128) -> (String, i128) {
    let x = Dyadic::abs_of(mid);
    let target = Mid::new(x.sig.clone().into(), mid.exponent());
    let first = first_digit_exponent(&x, limit);
    let reads_back = |c: &UBig, k: i128| {
        let c = Dyadic {
            sig: c.clone(),
            exp: 0,
        };
        scale::to_bits(&c, &Power::int(10, k), bits, limit).is_ok_and(|m| m == target)
    };
    // An n-digit decimal c * 10^k that reads back, if any.
    let try_digits = |n: i128| {
        let k = first - n + 1;
        let size = n.unsigned_abs() * 10 / 3 + 2;
        let nearest = scale::to_int(&x, &Power::int(10, -k), IntRule::Nearest, size, limit);
        if reads_back(&nearest, k) {
            return Some((nearest, k));
        }
        let floor = scale::to_int(&x, &Power::int(10, -k), IntRule::Floor, size, limit);
        let other = if nearest == floor {
            floor + UBig::ONE
        } else {
            floor
        };
        reads_back(&other, k).then_some((other, k))
    };
    let mut hi = ((i128::from(bits) * LOG10_2_Q64) >> 64) + 2;
    let mut best = loop {
        match try_digits(hi) {
            Some(found) => break found,
            None => hi += 1, // not expected: the bound above always suffices
        }
    };
    let mut lo = 1;
    while lo < hi {
        let n = (lo + hi) / 2;
        match try_digits(n) {
            Some(found) => (best, hi) = (found, n),
            None => lo = n + 1,
        }
    }
    let (mut c, mut k) = best;
    let ten = UBig::from(10u8);
    while (&c % &ten) == UBig::ZERO {
        c /= &ten;
        k += 1;
    }
    let digits = c.to_string();
    let exp = k + digits.len() as i128 - 1;
    (digits, exp)
}

/// `floor(log10(x))`, for a nonzero `x`.
fn first_digit_exponent(x: &Dyadic, limit: u128) -> i128 {
    // x lies in [2^(lead-1), 2^lead); the estimate is within 1 of the answer.
    let mut e = ((x.lead() - 1) * LOG10_2_Q64) >> 64;
    loop {
        let leading = scale::to_int(x, &Power::int(10, -e), IntRule::Floor, 8, limit);
        if leading >= UBig::from(10u8) {
            e += 1;
        } else if leading == UBig::ZERO {
            e -= 1;
        } else {
            return e;
        }
    }
}

#[cfg(test)]
mod tests;
