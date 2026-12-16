// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Complex numbers inside [`Number`]: their normal form, arithmetic and
//! text. The rules are RFC 0001's ("Complex numbers").

use core::cmp::Ordering;
use core::fmt;
use core::hash::{Hash, Hasher};
use std::borrow::Cow;

use super::{Number, Repr};
use crate::error::NumError;
use crate::integer::Integer;
use crate::rational::Rational;
use crate::real::{self, Exact, Op, Precision, Real};

/// A complex number with two machine parts, stored inline.
///
/// Each part follows the rules of machine reals: 0 or a normal `f64`, never
/// `-0.`, infinite or NaN, so comparing bits compares values.
#[derive(Clone, Copy)]
pub(super) struct MachineParts {
    re: f64,
    im: f64,
}

impl PartialEq for MachineParts {
    fn eq(&self, other: &Self) -> bool {
        self.re.to_bits() == other.re.to_bits() && self.im.to_bits() == other.im.to_bits()
    }
}

impl Eq for MachineParts {}

impl Hash for MachineParts {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.re.to_bits().hash(state);
        self.im.to_bits().hash(state);
    }
}

/// A complex number whose parts are exact numbers or big reals, never
/// machine reals, and whose imaginary part is never an exact 0.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct Parts {
    re: Number,
    im: Number,
}

// --- Normal form -----------------------------------------------------------

/// The number `re + im I` for real `re` and `im`, in normal form:
///
/// - an exact 0 imaginary part gives the real number `re`;
/// - a machine part makes both parts machine reals; if one of them is out
///   of the machine range, both become big reals with 53 bits instead;
/// - otherwise each part keeps its own type.
pub(super) fn from_parts(re: Number, im: Number) -> Number {
    debug_assert!(!re.is_complex() && !im.is_complex(), "parts are real");
    if im.is_exact() && im.is_zero() {
        return re;
    }
    if !(is_machine(&re) || is_machine(&im)) {
        return Number(Repr::Complex(Box::new(Parts { re, im })));
    }
    let (re, im) = (to_machine(&re), to_machine(&im));
    match (re.as_machine(), im.as_machine()) {
        (Some(re), Some(im)) => Number(Repr::MachineComplex(MachineParts { re, im })),
        _ => {
            let bits =
                Precision::Bits(core::num::NonZeroU32::new(Precision::MACHINE_BITS).expect("53"));
            Number(Repr::Complex(Box::new(Parts {
                re: Number::from(re.to_precision(bits)),
                im: Number::from(im.to_precision(bits)),
            })))
        }
    }
}

/// A machine complex number from two `f64`s with the machine-real rules
/// (0 or normal, no `-0.`).
pub(in crate::number) fn machine(re: f64, im: f64) -> Number {
    let clean = |x: f64| if x == 0.0 { 0.0 } else { x };
    Number(Repr::MachineComplex(MachineParts {
        re: clean(re),
        im: clean(im),
    }))
}

/// Is `n` a machine real?
fn is_machine(n: &Number) -> bool {
    n.as_real().is_some_and(Real::is_machine)
}

/// The precision in bits of `n` if it is a big real.
fn big_bits(n: &Number) -> Option<u32> {
    n.as_real()
        .filter(|x| !x.is_machine())
        .map(|x| x.precision().bits())
}

/// A real number converted to a machine real (a big real with 53 bits when
/// out of range).
fn to_machine(n: &Number) -> Real {
    match n.as_real() {
        Some(x) => x.to_precision(Precision::Machine),
        None => Real::from_rational(&rational(n), Precision::Machine),
    }
}

/// The exact value of a real exact number, as a fraction.
fn rational(n: &Number) -> Cow<'_, Rational> {
    n.exact().expect("an exact real number")
}

/// The exact value of any real number.
fn exact(n: &Number) -> Exact {
    match &n.0 {
        Repr::Integer(i) => Exact::integer(i),
        Repr::Rational(r) => Exact::rational(r),
        Repr::Real(x) => Exact::real(x),
        Repr::MachineComplex(_) | Repr::Complex(_) => unreachable!("parts are real"),
    }
}

// --- Parts -----------------------------------------------------------------

/// The real and imaginary parts of any number, borrowed where possible. A
/// real number has an exact 0 imaginary part.
pub(super) fn parts(n: &Number) -> (Cow<'_, Number>, Cow<'_, Number>) {
    match &n.0 {
        Repr::MachineComplex(m) => (
            Cow::Owned(machine_real(m.re)),
            Cow::Owned(machine_real(m.im)),
        ),
        Repr::Complex(p) => (Cow::Borrowed(&p.re), Cow::Borrowed(&p.im)),
        _ => (Cow::Borrowed(n), Cow::Owned(Number::ZERO)),
    }
}

/// Is the complex number `z` 0 (`0. + 0. I`)?
pub(super) fn is_zero(z: &Number) -> bool {
    match &z.0 {
        Repr::MachineComplex(m) => m.re == 0.0 && m.im == 0.0,
        _ => {
            let (re, im) = parts(z);
            re.is_zero() && im.is_zero()
        }
    }
}

/// Is the complex number `z` 1 (`1. + 0. I`)?
pub(super) fn is_one(z: &Number) -> bool {
    match &z.0 {
        Repr::MachineComplex(m) => m.re == 1.0 && m.im == 0.0,
        _ => {
            let (re, im) = parts(z);
            re.is_one() && im.is_zero()
        }
    }
}

fn machine_real(x: f64) -> Number {
    Number::from(Real::from_f64(x).expect("a valid machine part"))
}

// --- Arithmetic ------------------------------------------------------------

/// `a op b` where at least one of them is complex.
pub(super) fn arithmetic(a: &Number, b: &Number, op: Op) -> Result<Number, NumError> {
    if let (Some(x), Some(y)) = (machine_parts(a), machine_parts(b))
        && let Some((re, im)) = machine_arithmetic(x, y, op)
    {
        return Ok(machine(re, im));
    }
    let (ar, ai) = parts(a);
    let (br, bi) = parts(b);
    match op {
        Op::Add => Ok(from_parts(ar.checked_add(&br)?, ai.checked_add(&bi)?)),
        Op::Sub => Ok(from_parts(ar.checked_sub(&br)?, ai.checked_sub(&bi)?)),
        Op::Mul => product(&[&*ar, &*ai, &*br, &*bi], Shape::Mul),
        Op::Div => {
            NumError::check_division(a.is_zero(), b.is_zero())?;
            product(&[&*ar, &*ai, &*br, &*bi], Shape::Div)
        }
    }
}

/// The parts of a machine complex number or a machine real, as `f64`s.
pub(in crate::number) fn machine_parts(n: &Number) -> Option<(f64, f64)> {
    match &n.0 {
        Repr::MachineComplex(m) => Some((m.re, m.im)),
        Repr::Real(x) => x.as_machine().map(|x| (x, 0.0)),
        _ => None,
    }
}

/// `arithmetic` for machine numbers, straight on the `f64`s: the formulas
/// the general path ends in (an exact 0 imaginary part of a real operand
/// becomes `0.` there too). `None` on overflow, underflow or a zero
/// divisor, which the general path handles.
fn machine_arithmetic((a, b): (f64, f64), (c, d): (f64, f64), op: Op) -> Option<(f64, f64)> {
    let sum = |re: f64, im: f64| (valid(re) && valid(im)).then_some((re, im));
    match op {
        Op::Add => sum(a + c, b + d),
        Op::Sub => sum(a - c, b - d),
        Op::Mul => machine_mul(a, b, c, d),
        Op::Div if c != 0.0 || d != 0.0 => machine_div(a, b, c, d),
        Op::Div => None,
    }
}

/// Which formula `product` evaluates.
#[derive(Clone, Copy)]
enum Shape {
    /// `(a + b I) (c + d I) = (a c - b d) + (a d + b c) I`
    Mul,
    /// `(a + b I) / (c + d I) = ((a c + b d) + (b c - a d) I) / (c^2 + d^2)`
    Div,
}

/// A term `±x y` of a formula, as indices into `[a, b, c, d]`.
type Term = (usize, usize, bool);

impl Shape {
    /// The real part's numerator, the imaginary part's numerator and the
    /// common denominator (empty: 1).
    fn terms(self) -> ([Term; 2], [Term; 2], &'static [Term]) {
        const A: usize = 0;
        const B: usize = 1;
        const C: usize = 2;
        const D: usize = 3;
        match self {
            Shape::Mul => (
                [(A, C, false), (B, D, true)],
                [(A, D, false), (B, C, false)],
                &[],
            ),
            Shape::Div => (
                [(A, C, false), (B, D, false)],
                [(B, C, false), (A, D, true)],
                &[(C, C, false), (D, D, false)],
            ),
        }
    }
}

/// The product or quotient of `a + b I` and `c + d I` (`x = [a, b, c, d]`,
/// all real), the divisor already checked to be nonzero.
fn product(x: &[&Number; 4], shape: Shape) -> Result<Number, NumError> {
    if x.iter().any(|n| is_machine(n)) {
        return machine_product(x, shape);
    }
    if let Shape::Mul = shape
        && let Some(result) = big_product(x)
    {
        return result;
    }
    let (re, im, den) = shape.terms();
    Ok(from_parts(
        part(x, &re, den, None)?,
        part(x, &im, den, None)?,
    ))
}

/// `product` for four big-real parts, with three big products where that
/// pays (`real::complex_product`); `None` otherwise. Both parts are
/// rounded to the lowest precision of the four, as `part` rounds them.
fn big_product(x: &[&Number; 4]) -> Option<Result<Number, NumError>> {
    let bits = x
        .iter()
        .map(|n| big_bits(n))
        .collect::<Option<Vec<u32>>>()?;
    let bits = *bits.iter().min()?;
    let precision = Precision::Bits(core::num::NonZeroU32::new(bits).expect("bits > 0"));
    let e = x.map(exact);
    let result = real::complex_product([&e[0], &e[1], &e[2], &e[3]], precision)?;
    Some(result.map(|(re, im)| from_parts(Number::from(re), Number::from(im))))
}

/// One part of `product`: `(t[0] + t[1]) / (den[0] + den[1])`, exact when
/// every number involved is exact, else correctly rounded to the lowest
/// precision among the big reals involved, or to `precision` if given.
/// Terms with an exact 0 factor are not involved.
fn part(
    x: &[&Number; 4],
    t: &[Term; 2],
    den: &[Term],
    precision: Option<Precision>,
) -> Result<Number, NumError> {
    let live = |&(i, j, _): &Term| !(is_exact_zero(x[i]) || is_exact_zero(x[j]));
    let involved = t.iter().chain(den).filter(|t| live(t));
    let bits = involved
        .flat_map(|&(i, j, _)| [big_bits(x[i]), big_bits(x[j])])
        .flatten()
        .min();
    let precision = match (precision, bits) {
        (Some(p), _) => p,
        (None, Some(bits)) => Precision::Bits(core::num::NonZeroU32::new(bits).expect("bits > 0")),
        (None, None) => return exact_part(x, t, den),
    };
    let value = |&(i, j, minus): &Term| -> Result<Exact, NumError> {
        let p = exact(x[i]).mul(&exact(x[j]))?;
        Ok(if minus { p.neg() } else { p })
    };
    let n = [value(&t[0])?, value(&t[1])?];
    let one = Exact::integer(&Integer::ONE);
    let zero = Exact::integer(&Integer::ZERO);
    let d = match den {
        [] => [one, zero],
        [d0, d1] => [value(d0)?, value(d1)?],
        _ => unreachable!("two terms"),
    };
    Ok(Number::from(real::ratio(
        [&n[0], &n[1]],
        [&d[0], &d[1]],
        precision,
    )?))
}

/// `part` for exact numbers.
fn exact_part(x: &[&Number; 4], t: &[Term; 2], den: &[Term]) -> Result<Number, NumError> {
    let value = |&(i, j, minus): &Term| -> Result<Number, NumError> {
        // A term with an exact 0 factor is 0, even next to a big real
        // (whose product with an exact 0 would be a big zero).
        if is_exact_zero(x[i]) || is_exact_zero(x[j]) {
            return Ok(Number::ZERO);
        }
        let p = x[i].checked_mul(x[j])?;
        Ok(if minus { -p } else { p })
    };
    let n = value(&t[0])?.checked_add(&value(&t[1])?)?;
    match den {
        [] => Ok(n),
        [d0, d1] => n.checked_div(&value(d0)?.checked_add(&value(d1)?)?),
        _ => unreachable!("two terms"),
    }
}

fn is_exact_zero(n: &Number) -> bool {
    n.is_exact() && n.is_zero()
}

/// `product` when a part is a machine real: every part becomes a machine
/// real (as in Mathematica), and the standard formulas run on `f64`s. A
/// product that overflows or underflows is computed again exactly and
/// rounded to 53 bits, as for machine reals.
fn machine_product(x: &[&Number; 4], shape: Shape) -> Result<Number, NumError> {
    let f = x.map(|n| to_machine(n).as_machine());
    if let [Some(a), Some(b), Some(c), Some(d)] = f {
        let result = match shape {
            Shape::Mul => machine_mul(a, b, c, d),
            Shape::Div => machine_div(a, b, c, d),
        };
        if let Some((re, im)) = result {
            return Ok(machine(re, im));
        }
    }
    let m = x.map(|n| Number::from(to_machine(n)));
    let m = [&m[0], &m[1], &m[2], &m[3]];
    let (re, im, den) = shape.terms();
    let at_machine = Some(Precision::Machine);
    Ok(from_parts(
        part(&m, &re, den, at_machine)?,
        part(&m, &im, den, at_machine)?,
    ))
}

/// Is `x` a valid machine part (0 or normal)?
fn valid(x: f64) -> bool {
    x == 0.0 || x.is_normal()
}

/// Is `p`, a product of two valid machine numbers, free of overflow and
/// underflow?
fn clean_product(p: f64, x: f64, y: f64) -> bool {
    p.is_normal() || (p == 0.0 && (x == 0.0 || y == 0.0))
}

/// `(a + b I) (c + d I)` with a fused multiply-add per part; `None` on
/// overflow or underflow.
fn machine_mul(a: f64, b: f64, c: f64, d: f64) -> Option<(f64, f64)> {
    let (bd, bc) = (b * d, b * c);
    let products_clean = clean_product(a * c, a, c)
        && clean_product(a * d, a, d)
        && clean_product(bd, b, d)
        && clean_product(bc, b, c);
    let re = a.mul_add(c, -bd);
    let im = a.mul_add(d, bc);
    (products_clean && valid(re) && valid(im)).then_some((re, im))
}

/// `(a + b I) / (c + d I)` by Smith's method, which avoids overflow in
/// `c^2 + d^2`; `None` on overflow or underflow.
fn machine_div(a: f64, b: f64, c: f64, d: f64) -> Option<(f64, f64)> {
    let (nr, ni, den) = if c.abs() >= d.abs() {
        let r = d / c;
        (b.mul_add(r, a), (-a).mul_add(r, b), d.mul_add(r, c))
    } else {
        let r = c / d;
        (a.mul_add(r, b), b.mul_add(r, -a), c.mul_add(r, d))
    };
    let (re, im) = (nr / den, ni / den);
    // A part that comes out 0 from a nonzero numerator has underflowed.
    let ok = |q: f64, n: f64| q.is_normal() || (q == 0.0 && n == 0.0);
    (den.is_finite() && ok(re, nr) && ok(im, ni)).then_some((re, im))
}

/// `|z|` for a complex `z`: exact when the parts are exact and the result
/// is rational (`|3 + 4 I| == 5`), `None` when it is not (`|1 + I|`),
/// otherwise correctly rounded like the other operations.
pub(super) fn abs(z: &Number) -> Result<Option<Number>, NumError> {
    if let Repr::MachineComplex(m) = z.0
        && let Some(h) = pow::machine_abs(m.re, m.im)
    {
        return Ok(Some(machine_real(h)));
    }
    let (re, im) = parts(z);
    if let Repr::MachineComplex(_) = z.0 {
        // Overflow: compute exactly, round to 53 bits.
        let h = real::hypot(&exact(&re), &exact(&im), Precision::Machine)?;
        return Ok(Some(Number::from(h)));
    }
    let bits = [&*re, &*im]
        .into_iter()
        .filter(|n| !is_exact_zero(n))
        .filter_map(big_bits)
        .min();
    let Some(bits) = bits else {
        // Exact parts: |z|^2 is a fraction, and |z| is one if both its
        // numerator and denominator are perfect squares.
        let square = re.checked_mul(&re)?.checked_add(&im.checked_mul(&im)?)?;
        let square = rational(&square).into_owned();
        let (Some(p), Some(q)) = (square.numer().root_exact(2), square.denom().root_exact(2))
        else {
            return Ok(None);
        };
        return Ok(Some(Number::from(Rational::new(p, q).expect("q > 0"))));
    };
    let precision = Precision::Bits(core::num::NonZeroU32::new(bits).expect("bits > 0"));
    Ok(Some(Number::from(real::hypot(
        &exact(&re),
        &exact(&im),
        precision,
    )?)))
}

/// `floor`, `ceil` or `round` of a complex number: the rule applied to each
/// part, as in Mathematica (`Floor[1.5 + 2.5 I] == 1 + 2 I`).
pub(super) fn to_gaussian(
    z: &Number,
    rule: fn(&Number) -> Result<Number, NumError>,
) -> Result<Number, NumError> {
    let (re, im) = parts(z);
    Ok(from_parts(rule(&re)?, rule(&im)?))
}

/// `-z`.
pub(super) fn neg(z: &Number) -> Number {
    match &z.0 {
        Repr::MachineComplex(m) => machine(-m.re, -m.im),
        Repr::Complex(p) => Number(Repr::Complex(Box::new(Parts {
            re: -&p.re,
            im: -&p.im,
        }))),
        _ => unreachable!("complex"),
    }
}

// --- Order and text --------------------------------------------------------

/// Compares two numbers of which at least one is complex: by real part,
/// then by imaginary part (RFC 0001, "Complex numbers").
pub(super) fn cmp(a: &Number, b: &Number) -> Ordering {
    let (ar, ai) = parts(a);
    let (br, bi) = parts(b);
    ar.cmp(&br).then_with(|| ai.cmp(&bi))
}

/// Writes a complex number as Mathematica's `InputForm` does: `1 + 2*I`,
/// `1/2 - I/2`, `(-3*I)/2`, `0. + 1.*I`, ``1.`30.*I``.
pub(super) fn fmt(z: &Number, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (re, im) = parts(z);
    if is_exact_zero(&re) {
        return write_imaginary(&im, f);
    }
    write!(f, "{re}")?;
    if im.is_negative() {
        f.write_str(" - ")?;
        write_imaginary(&-&*im, f)
    } else {
        f.write_str(" + ")?;
        write_imaginary(&im, f)
    }
}

/// Writes `im I` on its own: `I`, `-I`, `2*I`, `I/2`, `-1/2*I`, `(3*I)/2`.
fn write_imaginary(im: &Number, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    if let Some(n) = im.as_integer() {
        return match n.to_i64() {
            Some(1) => f.write_str("I"),
            Some(-1) => f.write_str("-I"),
            _ => write!(f, "{n}*I"),
        };
    }
    if let Some(r) = im.as_rational() {
        let (p, q) = (r.numer(), r.denom());
        return match p.to_i64() {
            Some(1) => write!(f, "I/{q}"),
            Some(-1) => write!(f, "-1/{q}*I"),
            _ => write!(f, "({p}*I)/{q}"),
        };
    }
    write!(f, "{im}*I")
}

/// The debug form: `Complex(re, im)` with the parts' debug forms.
pub(super) fn debug(z: &Number, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let (re, im) = parts(z);
    write!(f, "Complex({re:?}, {im:?})")
}

mod pow;

pub(super) use pow::{machine_abs, negative_half_pow, pow};

#[cfg(test)]
mod tests;
