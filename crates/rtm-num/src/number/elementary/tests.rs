// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use proptest::prelude::*;

use super::*;

/// A number from text: a literal, a fraction `p/q`, or `a + b I` written
/// `a, b`.
fn n(text: &str) -> Number {
    if let Some((a, b)) = text.split_once(',') {
        return Number::complex(n(a.trim()), n(b.trim())).unwrap();
    }
    if let Some((p, q)) = text.split_once('/') {
        let r = Rational::new(p.parse().unwrap(), q.parse().unwrap()).unwrap();
        return Number::from(r);
    }
    text.parse().unwrap()
}

/// A value as Mathematica's `InputForm` prints it: `a`, `a + b*I` or
/// `a - b*I`.
fn value(text: &str) -> Number {
    for (sep, negative) in [(" + ", false), (" - ", true)] {
        if let Some((a, b)) = text.split_once(sep) {
            let b = n(b.strip_suffix("*I").unwrap());
            return Number::complex(n(a), if negative { -b } else { b }).unwrap();
        }
    }
    n(text)
}

/// `f` applied to `x`.
fn apply(f: &str, x: &Number) -> Result<Option<Number>, NumError> {
    match f {
        "Exp" => x.exp(),
        "Log" => x.ln(),
        "Sin" => x.sin(),
        "Cos" => x.cos(),
        "Tan" => x.tan(),
        _ => unreachable!("{f}"),
    }
}

/// Is `x` within one unit in the last place of `want`, and machine
/// exactly when `want` is? A complex `x` is compared part by part, within
/// two units in the last place of `|want|`: a part much smaller than the
/// other is only that accurate (Mathematica's too).
fn close(x: &Number, want: &Number) -> bool {
    let ulps = if want.is_complex() {
        "4.440892098500626*^-16"
    } else {
        "2.220446049250313*^-16"
    };
    let size = want.abs().unwrap().unwrap();
    let bound = size.checked_mul(&n(ulps)).unwrap();
    let part = |a: &Number, b: &Number| {
        if b.is_zero() {
            return a.is_zero();
        }
        a.checked_sub(b).unwrap().abs().unwrap().unwrap() <= bound
    };
    machine(x).is_some() == machine(want).is_some()
        && x.is_complex() == want.is_complex()
        && part(&x.re(), &want.re())
        && part(&x.im(), &want.im())
}

/// Mathematica 15.0.1's values. Big ones are 30-digit values of the exact
/// input, since Mathematica's own machine-derived digits there are not all
/// correct (`Exp[1.*^10]` has 6). The `libm` values are within an ulp but
/// not always correctly rounded: `Exp[1.]` is `2.7182818284590455` here.
const MATHEMATICA: &[(&str, &str, &str)] = &[
    ("Exp", "0.", "1."),
    ("Exp", "1.", "2.718281828459045"),
    ("Exp", "-1.", "0.36787944117144233"),
    ("Exp", "0.5", "1.6487212707001282"),
    ("Exp", "709.", "8.218407461554972*^307"),
    ("Exp", "-708.", "3.307553003638408*^-308"),
    (
        "Exp",
        "710.",
        "2.233994766161711031253644458116810006568`30*^308",
    ),
    (
        "Exp",
        "1000.",
        "1.970071114017046993888879352243323125317`30*^434",
    ),
    (
        "Exp",
        "1.*^10",
        "1.07775060795856491021424629591275782756`30*^4342944819",
    ),
    ("Log", "1.", "0."),
    ("Log", "2.", "0.6931471805599453"),
    ("Log", "10.", "2.302585092994046"),
    ("Log", "1.*^300", "690.7755278982137"),
    ("Log", "1.*^-300", "-690.7755278982137"),
    ("Log", "-2.", "0.6931471805599453 + 3.141592653589793*I"),
    ("Sin", "1.", "0.8414709848078965"),
    ("Sin", "0.5", "0.479425538604203"),
    ("Sin", "100.", "-0.5063656411097588"),
    ("Sin", "3.141592653589793", "1.2246467991473532*^-16"),
    ("Sin", "1.*^22", "-0.8522008497671888"),
    ("Sin", "1.*^300", "-0.8178819121159085"),
    ("Cos", "0.", "1."),
    ("Cos", "1.", "0.5403023058681398"),
    ("Tan", "1.", "1.557407724654902"),
    ("Tan", "-2.", "2.185039863261519"),
    ("Tan", "1.5707963267948966", "1.633123935319537*^16"),
    (
        "Exp",
        "1., 2.",
        "-1.1312043837568135 + 2.4717266720048188*I",
    ),
    ("Exp", "1., 0.", "2.718281828459045 + 0.*I"),
    (
        "Exp",
        "-0.5, 3.",
        "-0.6004608020736252 + 0.08559361158720341*I",
    ),
    (
        "Exp",
        "1000., 1.",
        "1.064433965627625280273989967209767228860`30*^434 + \
         1.657757680453514297593293161663013348052`30*^434*I",
    ),
    ("Log", "1., 1.", "0.3465735902799727 + 0.7853981633974483*I"),
    ("Log", "-1., 0.", "0. + 3.141592653589793*I"),
    ("Log", "0.6, 0.8", "0. + 0.9272952180016123*I"),
    (
        "Log",
        "-3., -4.",
        "1.6094379124341003 - 2.214297435588181*I",
    ),
    (
        "Log",
        "1.*^300, 1.*^300",
        "691.1221014884936 + 0.7853981633974483*I",
    ),
    ("Sin", "1., 1.", "1.2984575814159773 + 0.6349639147847361*I"),
    ("Sin", "0., 1.", "0. + 1.1752011936438014*I"),
    (
        "Sin",
        "1.*^300, 1.",
        "-1.2620577401517215 - 0.6761944455785777*I",
    ),
    (
        "Sin",
        "1., 1000.",
        "8.288788402267571487966465808315066740261`30*^433 + \
         5.322169828138126401369949836048836144300`30*^433*I",
    ),
    ("Cos", "1., 1.", "0.8337300251311491 - 0.9888977057628651*I"),
    (
        "Cos",
        "-2., 0.5",
        "-0.4692579782290534 + 0.473830620416407*I",
    ),
    (
        "Cos",
        "1., 800.",
        "7.365332339863412431880155841082103939871`30*^346 - \
         1.147082548075384420420948319114210927736`30*^347*I",
    ),
    (
        "Tan",
        "1., 1.",
        "0.27175258531951174 + 1.0839233273386946*I",
    ),
    ("Tan", "1., 20.", "7.726035185161155*^-18 + 1.*I"),
];

#[test]
fn functions_match_mathematica() {
    for &(f, x, want) in MATHEMATICA {
        let got = apply(f, &n(x)).unwrap().unwrap();
        assert!(close(&got, &value(want)), "{f}[{x}] = {got}, not {want}");
    }
}

/// Deliberate differences, each checked against the true value: an
/// underflow is a big real here and `0.` in Mathematica (a part of a
/// complex number makes both big reals), and the tangent of
/// the `f64` nearest `π/2` with an imaginary `0.` is a number here and
/// `ComplexInfinity` there (real `Tan[1.5707963267948966]` is a number in
/// both).
const DIFFERENCES: &[(&str, &str, &str)] = &[
    // -sin a sinh b underflows; Mathematica gives 1. + 0. I.
    ("Cos", "1.*^-200, 1.*^-200", "1.`30 - 1.`30*^-400*I"),
    (
        "Exp",
        "-1000.",
        "5.075958897549456765291809479574336919306`30*^-435",
    ),
    (
        "Exp",
        "-1000., 1.",
        "2.742552296837871864642363789062502403654`30*^-435 + \
         4.271272132365346034197449017946253704494`30*^-435*I",
    ),
    (
        "Tan",
        "1., 1000.",
        "4.685674878815269769145050433301098256130`30*^-869 + 1.`30*I",
    ),
    (
        "Tan",
        "1.5707963267948966, 0.",
        "1.633123935319537*^16 + 0.*I",
    ),
];

#[test]
fn differences_from_mathematica() {
    for &(f, x, want) in DIFFERENCES {
        let got = apply(f, &n(x)).unwrap().unwrap();
        assert!(close(&got, &value(want)), "{f}[{x}] = {got}, not {want}");
    }
}

#[test]
fn powers_match_mathematica() {
    for (base, exp, want) in [
        ("-2", "2.", "4."),
        ("-2.", "3.", "-8."),
        (
            "-2.",
            "2.5",
            "1.7319121124709869*^-15 + 5.656854249492381*I",
        ),
        ("-4.", "0.5", "1.2246467991473532*^-16 + 2.*I"),
        ("-8.", "0.3333333333333333", "1. + 1.732050807568877*I"),
        ("-8.", "1/3", "1.0000000000000002 + 1.7320508075688772*I"),
        ("-8.", "2/3", "-1.999999999999999 + 3.464101615137754*I"),
        ("-2.", "1/5", "0.9293164906031477 + 0.6751879523998812*I"),
        ("-1.", "1/3", "0.5000000000000001 + 0.8660254037844386*I"),
        ("-2", "0.5", "8.659560562354932*^-17 + 1.414213562373095*I"),
        ("-1", "0.5", "6.123233995736766*^-17 + 1.*I"),
        ("2.`30", "0.5", "1.4142135623730951"),
        ("2.", "1.5`30", "2.8284271247461903"),
        ("1/3", "0.5", "0.5773502691896257"),
        ("2", "0.5", "1.4142135623730951"),
        ("2.", "-3.5", "0.08838834764831845"),
        ("1.5", "2.5", "2.7556759606310752"),
        ("0", "0.5", "0."),
        ("2", "0.", "1."),
        ("1", "0.5", "1."),
        ("2.", "1000.5", "1.5153420044823246*^301"),
        (
            "2",
            "100000.",
            "9.990020930143845079440327643300335909804`30*^30102",
        ),
        ("2", "2., 3.", "-1.947977671863125 + 3.493620327099486*I"),
        ("2.", "0, 1", "0.7692389013639721 + 0.6389612763136348*I"),
        ("0, 1", "0.5", "0.7071067811865476 + 0.7071067811865475*I"),
        ("1, 1", "0.5", "1.0986841134678098 + 0.45508986056222733*I"),
        ("0, 1", "0., 1.", "0.20787957635076193 + 0.*I"),
        ("1., 1.", "1/3", "1.0842150814913512 + 0.2905145555072514*I"),
        ("1., 1.", "2/3", "1.0911236359717216 + 0.6299605249474365*I"),
        ("0, 0", "1., 0.", "0. + 0.*I"),
    ] {
        let got = n(base).pow(&n(exp)).unwrap().unwrap();
        assert!(
            close(&got, &value(want)),
            "{base}^{exp} = {got}, not {want}"
        );
    }
    // An underflow: 0. in Mathematica.
    let got = n("0.5").pow(&n("100000.")).unwrap().unwrap();
    let want = value("1.000998903798694166816264713193306248499`30*^-30103");
    assert!(close(&got, &want), "{got}");
}

#[test]
fn undefined_and_out_of_range_values_are_errors() {
    for (f, x, error) in [
        ("Log", "0.", NumError::Indeterminate),
        ("Log", "0., 0.", NumError::Indeterminate),
        ("Exp", "1.*^300", NumError::Overflow),
        ("Exp", "-1.*^300", NumError::Underflow),
        ("Sin", "1., 1.*^300", NumError::Overflow),
    ] {
        assert_eq!(apply(f, &n(x)), Err(error), "{f}[{x}]");
    }
    for (base, exp, error) in [
        ("0", "0.", NumError::Indeterminate),
        ("0.", "0.", NumError::Indeterminate),
        ("0", "-0.5", NumError::DivisionByZero),
        ("0.", "-1.5", NumError::DivisionByZero),
        ("0.", "0., 1.", NumError::Indeterminate),
        ("2.", "1.*^300", NumError::Overflow),
        ("2.", "-1.*^300", NumError::Underflow),
        ("-2.", "1.*^300, 1.", NumError::Overflow),
    ] {
        assert_eq!(n(base).pow(&n(exp)), Err(error), "{base}^{exp}");
    }
}

/// Exact numbers are the evaluator's; big reals wait for Phase 3.
#[test]
fn exact_and_big_numbers_have_no_values_yet() {
    for f in ["Exp", "Log", "Sin", "Cos", "Tan"] {
        for x in ["2", "1/2", "1, 1", "1.`30", "1.`30, 2.`30"] {
            assert_eq!(apply(f, &n(x)), Ok(None), "{f}[{x}]");
        }
    }
    for (base, exp) in [("2", "1.5`30"), ("2.`30", "1.5`30"), ("2", "0, 1")] {
        assert_eq!(n(base).pow(&n(exp)), Ok(None), "{base}^{exp}");
    }
}

fn machine_real() -> impl Strategy<Value = f64> {
    prop_oneof![-50.0..50.0, -1e6..1e6f64]
}

proptest! {
    /// `e^(log x) == x` and `log(e^x) == x` within a few ulps.
    #[test]
    fn exp_and_log_are_inverse(x in 1e-300..1e300f64, y in -700.0..700.0f64) {
        let x = Number::from(Real::from_f64(x).unwrap());
        let back = x.ln().unwrap().unwrap().exp().unwrap().unwrap();
        let tolerance = |a: &Number| a.abs().unwrap().unwrap().checked_mul(&n("1.*^-13")).unwrap();
        let d = back.checked_sub(&x).unwrap().abs().unwrap().unwrap();
        prop_assert!(d <= tolerance(&x), "{x}: {back}");
        let y = Number::from(Real::from_f64(y).unwrap());
        let back = y.exp().unwrap().unwrap().ln().unwrap().unwrap();
        let d = back.checked_sub(&y).unwrap().abs().unwrap().unwrap();
        prop_assert!(d <= n("1.*^-13"), "{y}: {back}");
    }

    /// `sin^2 z + cos^2 z == 1` for complex `z`.
    #[test]
    fn sine_and_cosine_fit(a in machine_real(), b in -5.0..5.0f64) {
        let z = Number::complex(
            Number::from(Real::from_f64(a).unwrap()),
            Number::from(Real::from_f64(b).unwrap()),
        )
        .unwrap();
        let (s, c) = (z.sin().unwrap().unwrap(), z.cos().unwrap().unwrap());
        let one = s.checked_mul(&s).unwrap().checked_add(&c.checked_mul(&c).unwrap()).unwrap();
        let d = one.checked_sub(&n("1.")).unwrap().abs().unwrap().unwrap();
        prop_assert!(d <= n("1.*^-10"), "{z}: {one}");
    }

    /// `tan z == sin z / cos z`.
    #[test]
    fn tangent_is_sine_over_cosine(a in -10.0..10.0f64, b in -30.0..30.0f64) {
        let z = Number::complex(
            Number::from(Real::from_f64(a).unwrap()),
            Number::from(Real::from_f64(b).unwrap()),
        )
        .unwrap();
        let t = z.tan().unwrap().unwrap();
        let q = z.sin().unwrap().unwrap().checked_div(&z.cos().unwrap().unwrap()).unwrap();
        let d = t.checked_sub(&q).unwrap().abs().unwrap().unwrap();
        let size = q.abs().unwrap().unwrap().checked_add(&n("1.")).unwrap();
        prop_assert!(d <= size.checked_mul(&n("1.*^-12")).unwrap(), "{z}: {t} vs {q}");
    }
}
