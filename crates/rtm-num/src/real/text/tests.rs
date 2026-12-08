// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::super::{big, round};
use super::*;
use crate::test_util::{any_normal_f64, any_rational, any_real, bits};
use crate::{Integer, Rational};

fn real(s: &str) -> Real {
    s.parse()
        .unwrap_or_else(|e| panic!("{s:?} did not parse: {e}"))
}

fn rat(n: i64, d: i64) -> Rational {
    Rational::new(Integer::from(n), Integer::from(d)).unwrap()
}

/// `m * 10^e` as an exact fraction.
fn decimal(m: &Integer, e: i64) -> Rational {
    scaled(m, 10, e)
}

/// `m * radix^e` as an exact fraction.
fn scaled(m: &Integer, radix: u32, e: i64) -> Rational {
    let p = Integer::from(radix).pow(e.unsigned_abs()).unwrap();
    if e >= 0 {
        Rational::from(m * &p)
    } else {
        Rational::new(m.clone(), p).unwrap()
    }
}

fn digits(d: f64) -> Precision {
    Precision::from_digits(d).unwrap()
}

// --- Reading -----------------------------------------------------------------

#[test]
fn machine_literals() {
    for (s, v) in [
        ("1.5", 1.5),
        ("1.", 1.0),
        ("-1.5", -1.5),
        ("+2.25", 2.25),
        (".5", 0.5),
        ("15", 15.0),
        ("1.5*^10", 1.5e10),
        ("1.5*^-7", 1.5e-7),
        ("1.5*^+3", 1500.0),
        ("0.1", 0.1),
        // 17 significant digits are still machine; leading zeros don't count.
        ("1.2345678901234567", 1.2345678901234567),
        ("0.000000000000000000001234567", 1.234567e-21),
        ("99999999999999999.", 1e17),
        // A machine mark makes any literal machine.
        ("1.23456789012345678`", 1.234_567_890_123_456_7),
        ("1.5`*^3", 1500.0),
    ] {
        let x = real(s);
        assert!(x.is_machine(), "{s}");
        assert_eq!(x.to_f64(), Some(v), "{s}");
    }
}

#[test]
fn big_literals() {
    // (text, exact value, precision), checked against Mathematica's
    // `Precision`: 18 or more significant digits give log10(digits) digits
    // of precision, a mark gives its digits.
    let cases = [
        (
            "1.23456789012345678",
            decimal(&Integer::from(123_456_789_012_345_678i64), -17),
            bits(57),
        ),
        ("1.00000000000000000", rat(1, 1), digits(17.0)),
        (
            "1234567890123456789.",
            rat(1_234_567_890_123_456_789, 1),
            bits(61),
        ),
        ("1.5`30", rat(3, 2), digits(30.0)),
        ("1.5`30.", rat(3, 2), digits(30.0)),
        ("-1.5`30", rat(-3, 2), digits(30.0)),
        ("1.5`30*^10", rat(15_000_000_000, 1), digits(30.0)),
        ("1.5`30.*^-7", rat(15, 100_000_000), digits(30.0)),
        ("1.5`0.5", rat(3, 2), bits(2)),
        ("1.5`15.9", rat(3, 2), bits(53)),
        ("1234567`30", rat(1_234_567, 1), digits(30.0)),
        // 2^67: 67 bits hold it exactly, though 67 bits also hold 2^67 - 1.
        (
            "147573952589676412928.",
            Rational::from(Integer::from(2).pow(67).unwrap()),
            bits(67),
        ),
        ("0.1`20", rat(1, 10), digits(20.0)),
    ];
    for (s, value, precision) in cases {
        let x = real(s);
        assert_eq!(x.precision(), precision, "{s}");
        assert_eq!(x, Real::from_rational(&value, precision), "{s}");
    }
}

#[test]
fn zero_literals() {
    for s in [
        "0.",
        "-0.",
        "0",
        "000.000",
        "0.0000000000000000000000",
        "0.*^99999999999999999999999999999999999999999",
    ] {
        let x = real(s);
        assert!(x.is_machine() && x.is_zero(), "{s}");
        assert_eq!(x.to_f64().map(f64::to_bits), Some(0), "{s}: no -0.");
    }
    // Mathematica turns 0.`30 into a machine 0.; a big zero keeps its bits.
    let x = real("-0.`30");
    assert!(x.is_zero() && !x.is_machine());
    assert_eq!(x.precision(), digits(30.0));
}

#[test]
fn machine_overflow_and_underflow_give_big_reals() {
    // As in arithmetic: beyond the normal f64 range, a big real with 53 bits.
    for (s, value) in [
        ("1.*^400", decimal(&Integer::ONE, 400)),
        ("-1.*^-400", decimal(&Integer::MINUS_ONE, -400)),
        ("1.*^-310", decimal(&Integer::ONE, -310)), // subnormal as an f64
    ] {
        assert_eq!(
            real(s),
            Real::from_rational(&value, Precision::Machine),
            "{s}"
        );
        assert_eq!(real(s).precision(), bits(53), "{s}");
    }
}

#[test]
fn out_of_range_literals() {
    // 10^(10^21) is about 2^(3.3 * 10^21), beyond 2^(2^63).
    for s in [
        "1.*^1000000000000000000000",
        "1.*^-1000000000000000000000",
        "1.*^99999999999999999999999999999999999999999999",
        "-1.5`30*^-99999999999999999999999999999999999999999999",
    ] {
        assert_eq!(s.parse::<Real>(), Err(ParseNumberError::OutOfRange), "{s}");
    }
    // 10^(2 * 10^18) is about 2^(6.6 * 10^18): still in range.
    let x = real("1.5`30*^2000000000000000000");
    assert_eq!(x.to_string(), "1.5`30.*^2000000000000000000");
}

#[test]
fn other_bases() {
    let p = |s: &str, radix| Real::from_str_radix(s, radix);
    assert_eq!(p("ff.8", 16), Ok(real("255.5")));
    assert_eq!(p("FF.8", 16), Ok(real("255.5")));
    assert_eq!(p("1.01*^10", 2), Ok(real("1280.")));
    assert_eq!(p("z.i", 36), Ok(real("35.5")));
    // The precision mark counts digits in the literal's base.
    assert_eq!(
        p("1.8`30", 16),
        Ok(Real::from_rational(&rat(3, 2), bits(120)))
    );
    assert_eq!(
        p("1.1`30", 2),
        Ok(Real::from_rational(&rat(3, 2), bits(30)))
    );
    assert_eq!(p("1.1`5", 3), Ok(Real::from_rational(&rat(4, 3), bits(8))));
    assert_eq!(p("1.5", 1), Err(ParseNumberError::InvalidRadix(1)));
    assert_eq!(p("1.5", 37), Err(ParseNumberError::InvalidRadix(37)));
    assert_eq!(p("1.2", 2), Err(ParseNumberError::InvalidDigit));
    // Ties go to even in every base: 1.01 (binary) at 2 bits is 1, 1.11 is 2.
    assert_eq!(p("1.01`2", 2), Ok(Real::from_rational(&rat(1, 1), bits(2))));
    assert_eq!(p("1.11`2", 2), Ok(Real::from_rational(&rat(2, 1), bits(2))));
}

#[test]
fn machine_digit_limits_match_mathematica() {
    // The most significant digits that still give a machine real, for
    // bases 2 to 36, measured in Mathematica 14.
    const LIMITS: [usize; 35] = [
        53, 35, 28, 24, 22, 20, 19, 18, 17, 17, 16, 16, 15, 15, 15, 14, 14, 14, 14, 14, 13, 13, 13,
        13, 13, 13, 13, 12, 12, 12, 12, 12, 12, 12, 12,
    ];
    for (radix, limit) in (2..=36).zip(LIMITS) {
        assert_eq!(machine_digits(radix), limit, "base {radix}");
        let ones = |n: usize| format!("1.{}", "0".repeat(n - 1));
        assert!(
            Real::from_str_radix(&ones(limit), radix)
                .unwrap()
                .is_machine()
        );
        assert!(
            !Real::from_str_radix(&ones(limit + 1), radix)
                .unwrap()
                .is_machine()
        );
    }
}

#[test]
fn malformed_literals() {
    use ParseNumberError::{Empty, InvalidDigit, InvalidPrecision};
    for (s, e) in [
        ("", Empty),
        ("-", Empty),
        (".", Empty),
        ("`30", Empty),
        ("*^5", Empty),
        ("1.*^", Empty),
        ("1.*^-", Empty),
        ("1..5", InvalidDigit),
        ("1.5.", InvalidDigit),
        ("1_0.5", InvalidDigit),
        ("1.5e3", InvalidDigit),
        (" 1.5", InvalidDigit),
        ("1.5 ", InvalidDigit),
        ("--1.5", InvalidDigit),
        ("+-1.5", InvalidDigit),
        ("1.*^1.5", InvalidDigit),
        ("1.*^2*^3", InvalidDigit),
        ("inf", InvalidDigit),
        ("NaN", InvalidDigit),
        ("1.5`x", InvalidPrecision),
        ("1.5`0", InvalidPrecision),
        ("1.5`0.", InvalidPrecision),
        ("1.5`-3", InvalidPrecision),
        ("1.5`.", InvalidPrecision),
        ("1.5`1e3", InvalidPrecision),
        ("1.5`inf", InvalidPrecision),
        ("1.5``30", InvalidPrecision), // accuracy: Phase 3
        ("1.5`30`", InvalidPrecision),
        ("1.5`9999999999", InvalidPrecision), // more bits than a u32
    ] {
        assert_eq!(s.parse::<Real>(), Err(e), "{s:?}");
    }
}

// --- Writing -----------------------------------------------------------------

#[test]
fn machine_text_matches_mathematica() {
    // `ToString[x, InputForm]` in Mathematica 14.
    for (x, text) in [
        (1.5, "1.5"),
        (1.0, "1."),
        (-1.5, "-1.5"),
        (0.0, "0."),
        (-0.0, "0."),
        (100.0, "100."),
        (1e5, "100000."),
        (123456.0, "123456."),
        (1e6, "1.*^6"),
        (1234567.0, "1.234567*^6"),
        (1234567.8, "1.2345678*^6"),
        (123456.789, "123456.789"),
        (99999.95, "99999.95"),
        (999999.5, "999999.5"),
        (12345.6789, "12345.6789"),
        (0.0001, "0.0001"),
        (0.00001, "0.00001"),
        (0.000015, "0.000015"),
        (0.000012345, "0.000012345"),
        (0.00009999, "0.00009999"),
        (0.000001, "1.*^-6"),
        (1e-7, "1.*^-7"),
        (1.5e10, "1.5*^10"),
        (1.234567e-21, "1.234567*^-21"),
        (0.1 + 0.2, "0.30000000000000004"),
        (1.2345678901234567, "1.2345678901234567"),
        // Halfway between ...402 and ...403: the even one, as Mathematica.
        (838_346_341_159_440.0 + 0.25, "8.383463411594402*^14"),
        (-838_346_341_159_440.0 - 0.25, "-8.383463411594402*^14"),
    ] {
        assert_eq!(Real::from_f64(x).unwrap().to_string(), text, "{x:?}");
    }
}

#[test]
fn big_text() {
    let p30 = digits(30.0);
    let cases = [
        (Real::from_rational(&rat(3, 2), p30), "1.5`30."),
        (Real::from_rational(&rat(-3, 2), p30), "-1.5`30."),
        (Real::from_rational(&rat(1_000_000, 1), p30), "1.`30.*^6"),
        (Real::from_rational(&rat(999_999, 1), p30), "999999.`30."),
        (
            Real::from_rational(&rat(123_456_789, 1000), p30),
            "123456.789`30.",
        ),
        (Real::from_rational(&rat(1, 1000), p30), "0.001`30."),
        // Mathematica writes 1.`30.*^-5: its digits come from the stored
        // value just below 10^-5, ours from the shortest text.
        (Real::from_rational(&rat(1, 100_000), p30), "0.00001`30."),
        // 1/3 at 100 bits is 1/3 + 1.3 * 10^-31: 30 threes do not read back.
        (
            Real::from_rational(&rat(1, 3), p30),
            "0.3333333333333333333333333333335`30.",
        ),
        // 53 bits: the same digits as the machine real, precision 15.9.
        (
            Real::from_rational(&rat(1, 3), bits(53)),
            "0.3333333333333333`15.9",
        ),
        (Real::from_rational(&rat(3, 2), bits(2)), "1.5`0.6"),
        (Real::from_rational(&rat(1, 1), bits(1)), "1.`0.3"),
        (Real::from_rational(&rat(0, 1), p30), "0.`30."),
        (real("1.*^400"), "1.`15.9*^400"),
        (real("1.*^-400"), "1.`15.9*^-400"),
    ];
    for (x, text) in cases {
        assert_eq!(x.to_string(), text, "{x:?}");
    }
}

#[test]
fn display_honours_width() {
    assert_eq!(format!("{:>8}", real("1.5")), "     1.5");
    assert_eq!(format!("{:<8}|", real("1.5`2")), "1.5`2.  |");
}

#[test]
fn precision_text_reads_back() {
    let check = |b: u32| {
        let b = NonZeroU32::new(b).unwrap();
        let text = precision_text(b);
        assert_eq!(
            text.parse().ok().and_then(Precision::from_digits),
            Some(Precision::Bits(b)),
            "{b} bits -> {text}"
        );
        // The shortest form: an integer whenever one reads back.
        let whole = (f64::from(b.get()) * LOG10_2).floor();
        if Precision::from_digits(whole) == Some(Precision::Bits(b)) {
            assert_eq!(text, format!("{whole}."), "{b} bits");
        }
    };
    (1..=200_000).for_each(check);
    let mut b = 200_000u32;
    while let Some(next) = b.checked_add(b / 1000 + 7) {
        check(next);
        b = next;
    }
    check(u32::MAX);
}

#[test]
fn huge_exponents_round_trip() {
    // Repeated squaring reaches 3^(2^62): decimal exponent about 2 * 10^18.
    for start in [rat(3, 1), rat(1, 3)] {
        let mut x = Real::from_rational(&start, bits(20));
        for _ in 0..62 {
            x = x.checked_mul(&x).unwrap();
        }
        let text = x.to_string();
        assert_eq!(real(&text), x, "{text}");
    }
    assert_eq!(
        real("1.5`30*^-2000000000000000000").to_string(),
        "1.5`30.*^-2000000000000000000"
    );
}

// --- Random tests ------------------------------------------------------------

/// A random decimal literal: digits with a point somewhere, an exponent,
/// and no mark, a machine mark or a precision mark. Returns the text and
/// its exact value.
fn any_literal() -> impl Strategy<Value = (String, Rational)> {
    (
        any::<bool>(),
        "[0-9]{1,40}",
        any::<prop::sample::Index>(),
        -400i64..400,
        prop_oneof![
            Just(String::new()),
            Just("`".to_owned()),
            (1u32..80).prop_map(|p| format!("`{p}"))
        ],
    )
        .prop_map(|(negative, digits, point, exp, mark)| {
            let at = point.index(digits.len() + 1);
            let (whole, fraction) = digits.split_at(at);
            let sign = if negative { "-" } else { "" };
            let text = format!("{sign}{whole}.{fraction}{mark}*^{exp}");
            let n: Integer = digits.parse().unwrap();
            let n = if negative { -n } else { n };
            (text, decimal(&n, exp - fraction.len() as i64))
        })
}

/// Big reals anywhere in the exponent range, built directly.
fn any_extreme_big() -> impl Strategy<Value = Real> {
    (any::<i128>(), -(1i64 << 62)..(1i64 << 62), 1u32..150).prop_map(|(sig, exp, b)| {
        let mid = round(Mid::new(sig.into(), exp as isize), b);
        big(mid, NonZeroU32::new(b).unwrap())
    })
}

/// A random literal in a random base: the base, the text and its exact
/// value. Bases that are powers of two take a separate, exact path.
fn any_literal_in_any_base() -> impl Strategy<Value = (u32, String, Rational)> {
    (2u32..=36)
        .prop_flat_map(|radix| {
            let digit = prop::sample::select(
                (0..radix)
                    .map(|d| char::from_digit(d, radix).unwrap())
                    .collect::<Vec<_>>(),
            );
            (
                Just(radix),
                any::<bool>(),
                prop::collection::vec(digit, 1..40),
                any::<prop::sample::Index>(),
                -200i64..200,
                prop_oneof![
                    Just(String::new()),
                    Just("`".to_owned()),
                    (1u32..80).prop_map(|p| format!("`{p}"))
                ],
            )
        })
        .prop_map(|(radix, negative, digits, point, exp, mark)| {
            let digits: String = digits.into_iter().collect();
            let at = point.index(digits.len() + 1);
            let (whole, fraction) = digits.split_at(at);
            let sign = if negative { "-" } else { "" };
            let text = format!("{sign}{whole}.{fraction}{mark}*^{exp}");
            let n = Integer::from_str_radix(&digits, radix).unwrap();
            let n = if negative { -n } else { n };
            (radix, text, scaled(&n, radix, exp - fraction.len() as i64))
        })
}

/// Nonzero big reals of 1 to 300 bits, with decimal exponents up to about
/// ±400 (so that exact fractions stay cheap).
fn any_big() -> impl Strategy<Value = Real> {
    prop_oneof![
        (any_rational(), 1u32..300),
        (any::<bool>(), -400i64..400, 1u32..120)
            .prop_map(|(neg, e, b)| (decimal(&Integer::from(if neg { -7 } else { 3 }), e), b)),
        // Powers of two, where the gap to the next value below is half as
        // wide as the gap above.
        (-1300i64..1300, 1u32..300).prop_map(|(e, b)| (scaled(&Integer::ONE, 2, e), b)),
    ]
    .prop_filter("zero", |(r, _)| !r.is_zero())
    .prop_map(|(r, b)| Real::from_rational(&r, bits(b)))
}

/// A dyadic value for the scaling core.
fn any_dyadic() -> impl Strategy<Value = Dyadic> {
    (prop::collection::vec(any::<u64>(), 1..4), -300i128..300).prop_map(|(words, exp)| {
        let sig = words
            .iter()
            .fold(UBig::ONE, |acc, w| (acc << 64) + UBig::from(*w));
        Dyadic { sig, exp }
    })
}

proptest! {
    /// Every real reads back exactly from its text, at the same precision.
    #[test]
    fn text_round_trips(x in prop_oneof![any_real(), any_extreme_big()]) {
        let text = x.to_string();
        prop_assert_eq!(text.parse::<Real>(), Ok(x), "{}", text);
    }

    /// Reading is correctly rounded: the same as rounding the exact value.
    #[test]
    fn reading_is_correctly_rounded((text, value) in any_literal()) {
        let x = real(&text);
        prop_assert_eq!(&x, &Real::from_rational(&value, x.precision()), "{}", text);
    }

    /// The same in every base.
    #[test]
    fn reading_is_correctly_rounded_in_any_base((radix, text, value) in any_literal_in_any_base()) {
        let x = Real::from_str_radix(&text, radix).unwrap();
        prop_assert_eq!(&x, &Real::from_rational(&value, x.precision()), "base {}: {}", radix, text);
    }

    /// Machine literals read on the general path like the standard
    /// library's correctly rounded parser, which the fast path uses.
    #[test]
    fn machine_reading_matches_std(digits in "[1-9][0-9]{0,16}", exp in -300i32..300) {
        let ours = parse_general(&format!("{digits}.*^{exp}"), 10, EXACT_LIMIT).unwrap();
        let std: f64 = format!("{digits}e{exp}").parse().unwrap();
        prop_assume!(std.is_normal());
        prop_assert_eq!(ours.to_f64(), Some(std));
        prop_assert!(ours.is_machine());
    }

    /// A machine real and the same value as a 53-bit big real get the same
    /// digits: one from the standard library, the other from our search.
    #[test]
    fn machine_and_53_bit_digits_agree(
        x in prop_oneof![
            any_normal_f64(),
            // j + 1/4 and j + 3/4 near 10^15 often lie halfway between two
            // shortest decimals.
            (100_000_000_000_000u64..(1 << 50), any::<bool>(), any::<bool>()).prop_map(
                |(j, three, neg)| (j as f64 + if three { 0.75 } else { 0.25 }) * if neg { -1.0 } else { 1.0 }
            ),
        ]
    ) {
        let machine = Real::from_f64(x).unwrap();
        let big = machine.to_precision(bits(53));
        prop_assert_eq!(big.to_string().replace("`15.9", ""), machine.to_string());
    }

    /// The digits are the fewest that read back, and the closest among them:
    /// neither (n-1)-digit decimal around the value reads back, and the other
    /// n-digit decimal around it is no closer.
    #[test]
    fn digits_are_shortest_and_closest(x in any_big()) {
        let text = x.to_string();
        let mark = text.find('`').unwrap();
        let precision = text[mark + 1..].split("*^").next().unwrap();
        let mantissa = text[..mark].trim_start_matches('-');
        let exp: i64 = text.split_once("*^").map_or(0, |(_, e)| e.parse().unwrap());
        // mantissa * 10^exp = c * 10^k with c the n significant digits.
        let (whole, fraction) = mantissa.split_once('.').unwrap();
        let all = format!("{whole}{fraction}");
        let significant = all.trim_start_matches('0');
        let trailing = significant.len() - significant.trim_end_matches('0').len();
        let all = significant.trim_end_matches('0');
        let n = all.len() as i64;
        let k = exp - fraction.len() as i64 + trailing as i64;
        let value = x.abs().to_rational();
        let reads_back = |c: &Integer, k: i64| {
            real(&format!("{c}`{precision}*^{k}")) == x.abs()
        };
        // The two (n-1)-digit decimals around the value.
        if n > 1 {
            let unit = decimal(&Integer::ONE, k + 1);
            let below = value.checked_div(&unit).unwrap().floor();
            prop_assert!(!reads_back(&below, k + 1), "{} {}", text, below);
            prop_assert!(!reads_back(&(below + Integer::ONE), k + 1), "{}", text);
        }
        // The other n-digit decimal around the value.
        let printed: Integer = all.parse().unwrap();
        let printed_value = decimal(&printed, k);
        let other = if printed_value > value { &printed - &Integer::ONE } else { &printed + &Integer::ONE };
        if reads_back(&other, k) {
            let distance = |v: &Rational| (v - &value).abs();
            prop_assert!(distance(&printed_value) <= distance(&decimal(&other, k)), "{}", text);
        }
    }

    /// The bounds path of the scaling core agrees with the exact path.
    #[test]
    fn scaling_paths_agree(
        x in any_dyadic(),
        base in 2u32..=36,
        k in -1500i128..1500,
        b in 1u32..200,
    ) {
        let exact = u128::MAX;
        prop_assert_eq!(scale::to_bits(&x, &Power::int(base, k), b, 0), scale::to_bits(&x, &Power::int(base, k), b, exact));
        // Integer results only where they stay small enough to compute.
        let small = x.lead() + k * 6 < 4000;
        for rule in [IntRule::Floor, IntRule::Nearest].into_iter().filter(|_| small) {
            prop_assert_eq!(
                scale::to_int(&x, &Power::int(base, k), rule, 64, 0),
                scale::to_int(&x, &Power::int(base, k), rule, 64, exact)
            );
        }
    }

    /// Literals on or within one decimal unit of a rounding tie, where the
    /// bounds of the approximate path must be refined several times. A
    /// tie at `b` bits is `s * 2^f` with `s` odd of `b + 1` bits; its
    /// decimal expansion `s * 5^-f` has `-f` decimals.
    #[test]
    fn literals_near_ties_are_correctly_rounded(
        b in 1u32..120,
        high in any::<u128>(),
        f in -400i64..-1,
        offset in -1i64..=1,
        tail in "(|0|00001|99999)",
    ) {
        let s = (high >> (128 - b - 1)) | 1 | (1 << b); // odd, b + 1 bits
        let digits = Integer::from(s) * Integer::from(5).pow(f.unsigned_abs()).unwrap()
            + Integer::from(offset);
        let decimals = f.unsigned_abs() as usize;
        let text = format!("{digits:0>width$}", width = decimals + 1);
        let (whole, fraction) = text.split_at(text.len() - decimals);
        let precision = precision_text(NonZeroU32::new(b).unwrap());
        let literal = format!("{whole}.{fraction}{tail}`{precision}");
        let tail_value = if tail.is_empty() { Rational::from(Integer::ZERO) } else {
            decimal(&tail.parse().unwrap(), f - tail.len() as i64)
        };
        let value = decimal(&digits, f) + tail_value;
        let expected = Real::from_rational(&value, bits(b));
        for limit in [0, EXACT_LIMIT, u128::MAX] {
            prop_assert_eq!(&parse(&literal, 10, limit).unwrap(), &expected, "{}", literal);
        }
    }

    /// Literals exactly on a tie in bases 2 and 16, which take the exact
    /// path for powers of two: `s` odd with `4b + 1` bits, at `4b` bits.
    #[test]
    fn ties_in_power_of_two_bases_go_to_even(b in 1u32..30, high in any::<u128>(), e in -50i64..50) {
        let s = (high >> (128 - 4 * b - 1)) | 1 | (1 << (4 * b));
        let value = scaled(&Integer::from(s), 2, e);
        let expected = Real::from_rational(&value, bits(4 * b));
        let binary = format!("{s:b}`{}*^{e}", 4 * b);
        prop_assert_eq!(Real::from_str_radix(&binary, 2), Ok(expected.clone()), "{}", binary);
        // In base 16 the mark counts hex digits and *^ scales by 16.
        let shifted = Integer::from(s) * Integer::from(2).pow(e.rem_euclid(4) as u64).unwrap();
        let hex = format!("{}`{b}*^{}", shifted.to_string_radix(16), e.div_euclid(4));
        prop_assert_eq!(Real::from_str_radix(&hex, 16), Ok(expected), "{}", hex);
    }

    /// Reading and writing give the same results on both paths.
    #[test]
    fn text_paths_agree(x in any_real(), (text, _) in any_literal()) {
        prop_assert_eq!(to_text(&x, 0), to_text(&x, u128::MAX));
        prop_assert_eq!(parse_general(&text, 10, 0), parse_general(&text, 10, u128::MAX));
    }

    /// The fast path for decimal machine literals agrees with the general
    /// path on everything: literals of every shape, sign, mark and size,
    /// down to the subnormal range and up to overflow.
    #[test]
    fn machine_fast_path_agrees(
        sign in "(|-|\\+)",
        whole in "[0-9]{0,20}",
        fraction in "(|\\.[0-9]{0,20})",
        mark in "(|`|`20)",
        exp in prop_oneof![Just(String::new()), (-330i32..330).prop_map(|e| format!("*^{e}"))],
    ) {
        let text = format!("{sign}{whole}{fraction}{mark}{exp}");
        prop_assert_eq!(parse(&text, 10, EXACT_LIMIT), parse_general(&text, 10, EXACT_LIMIT), "{}", text);
    }

    /// Around the smallest normal `f64` (2.2250738585072014e-308), where
    /// the standard parser's subnormal rounding and our 53-bit rounding can
    /// differ. With a `` ` `` mark, any number of digits stays machine.
    #[test]
    fn machine_fast_path_at_the_bottom_of_the_range(m in 22_250_738_585_071_990u64..22_250_738_585_072_040) {
        for tail in ["", "0", "1", "49", "5", "500000000001", "51", "99"] {
            let e = 324 + tail.len();
            for text in [format!("{m}{tail}.*^-{e}"), format!("{m}{tail}.`*^-{e}")] {
                prop_assert_eq!(parse(&text, 10, EXACT_LIMIT), parse_general(&text, 10, EXACT_LIMIT), "{}", text);
            }
        }
    }
}
