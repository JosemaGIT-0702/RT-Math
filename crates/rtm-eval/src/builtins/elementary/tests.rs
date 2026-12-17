// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::testing::{kernel, messages, value};

/// Input and Mathematica 15's result in `InputForm`.
#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    // Exp is a power of E.
    ("Exp[x]", "E^x"),
    ("Exp[0]", "1"),
    ("Exp[1]", "E"),
    ("Exp[2]", "E^2"),
    ("Exp[1/2]", "Sqrt[E]"),
    ("Exp[0.]", "1."),
    ("Exp[709.]", "8.218407461554972*^307"),
    ("Exp[-708.]", "3.307553003638408*^-308"),
    // Log.
    ("Log[x]", "Log[x]"),
    ("Log[1.]", "0."),
    ("Log[-1.]", "0. + 3.141592653589793*I"),
    ("Log[-2.]", "0.6931471805599453 + 3.141592653589793*I"),
    ("Log[10.^300]", "690.7755278982137"),
    ("Log[1.*^-300]", "-690.7755278982137"),
    ("Log[1. + I]", "0.3465735902799727 + 0.7853981633974483*I"),
    ("Log[0.6 + 0.8 I]", "0. + 0.9272952180016123*I"),
    ("Log[-1. + 0. I]", "0. + 3.141592653589793*I"),
    ("Log[1.*^300 + 1.*^300 I]", "691.1221014884936 + 0.7853981633974483*I"),
    ("Log[2, x]", "Log[x]/Log[2]"),
    ("Log[x, y]", "Log[y]/Log[x]"),
    ("Log[2., x]", "1.4426950408889634*Log[x]"),
    ("Log[2., 8.]", "3."),
    ("Log[2, 8.]", "3."),
    ("Log[2.`30, 8.]", "3."),
    ("Log[2., 1.]", "0."),
    ("Log[-2., 8.]", "0.1392609706362244 - 0.6311808726237906*I"),
    // Exact values of Log.
    ("Log[1]", "0"),
    ("Log[Infinity]", "Infinity"),
    ("Log[-Infinity]", "Infinity"),
    ("Log[I Infinity]", "Infinity"),
    ("Log[-1]", "I*Pi"),
    ("Log[-2]", "I*Pi + Log[2]"),
    ("Log[-2/3]", "I*Pi - Log[3/2]"),
    ("Log[-1/2]", "I*Pi - Log[2]"),
    ("Log[I]", "(I/2)*Pi"),
    ("Log[-I]", "(-1/2*I)*Pi"),
    ("Log[2 I]", "(I/2)*Pi + Log[2]"),
    ("Log[-3 I]", "(-1/2*I)*Pi + Log[3]"),
    ("Log[I/2]", "(I/2)*Pi - Log[2]"),
    ("Log[1 + I]", "Log[1 + I]"),
    ("Log[1/2]", "-Log[2]"),
    ("Log[1/8]", "-Log[8]"),
    ("Log[2/3]", "-Log[3/2]"),
    ("Log[3/2]", "Log[3/2]"),
    ("Log[8]", "Log[8]"),
    ("Log[E]", "1"),
    ("Log[1/E]", "-1"),
    ("Log[E^2]", "2"),
    ("Log[E^(-3)]", "-3"),
    ("Log[E^(5/2)]", "5/2"),
    ("Log[Sqrt[E]]", "1/2"),
    ("Log[E^Pi]", "Pi"),
    ("Log[E^Sqrt[2]]", "Sqrt[2]"),
    ("Log[E^(I Sqrt[2])]", "I*Sqrt[2]"),
    ("Log[E^(2 I)]", "2*I"),
    ("Log[E^(4 I)]", "4*I - (2*I)*Pi"),
    ("Log[E^(-4 I)]", "-4*I + (2*I)*Pi"),
    ("Log[E^(1 + 4 I)]", "(1 + 4*I) - (2*I)*Pi"),
    ("Log[E^(3 + 7 I)]", "(3 + 7*I) - (2*I)*Pi"),
    ("Log[E^(2 Pi I/3)]", "((2*I)/3)*Pi"),
    ("Log[E^(4 I Pi/3)]", "((-2*I)/3)*Pi"),
    ("Log[E^x]", "Log[E^x]"),
    ("Log[E^(-x)]", "Log[E^(-x)]"),
    ("Log[Sqrt[2]]", "Log[2]/2"),
    ("Log[2^(2/3)]", "(2*Log[2])/3"),
    ("Log[(2/3)^(1/2)]", "-1/2*Log[3/2]"),
    ("Log[1/Sqrt[2]]", "-1/2*Log[2]"),
    ("Log[Sqrt[2]/2]", "-1/2*Log[2]"),
    ("Log[(-2)^(1/3)]", "(I*Pi + Log[2])/3"),
    ("Log[(-1)^(1/3)]", "(I/3)*Pi"),
    ("Log[I^(1/3)]", "(I/6)*Pi"),
    ("Log[(1 + I)^(1/3)]", "Log[(1 + I)^(1/3)]"),
    ("Log[2 Sqrt[2]]", "Log[2*Sqrt[2]]"),
    ("Log[2^x]", "Log[2^x]"),
    ("Log[x^2]", "Log[x^2]"),
    ("Log[-Pi]", "I*Pi + Log[Pi]"),
    ("Log[-2 Pi]", "I*Pi + Log[2*Pi]"),
    ("Log[-2 E]", "I*Pi + Log[2*E]"),
    ("Log[-Sqrt[2]]", "I*Pi + Log[2]/2"),
    ("Log[-E^2]", "2 + I*Pi"),
    ("Log[-1/E]", "-1 + I*Pi"),
    ("Log[I E]", "1 + (I/2)*Pi"),
    ("Log[I Pi]", "Log[I*Pi]"),
    ("Log[2 E]", "Log[2*E]"),
    ("Log[-x]", "Log[-x]"),
    ("Log[-E^(I Pi/3)]", "((-2*I)/3)*Pi"),
    ("Log[-E^(3 I Pi/4)]", "(-1/4*I)*Pi"),
    ("Log[I E^(I Pi/3)]", "((5*I)/6)*Pi"),
    ("Log[2 E^(I Pi/3)]", "Log[2*E^((I/3)*Pi)]"),
    ("Log[E^(I Pi + Sqrt[2])]", "Sqrt[2] + I*Pi"),
    ("Log[E^(-I Pi)]", "I*Pi"),
    ("Log[E^(I Pi)]", "I*Pi"),
    ("Log[2, Infinity]", "Infinity"),
    ("Log[Pi, Infinity]", "Infinity"),
    ("Log[Infinity, Pi]", "0"),
    ("Log[2, 8]", "3"),
    ("Log[4, 2]", "1/2"),
    ("Log[8, 4]", "2/3"),
    ("Log[4, 8]", "3/2"),
    ("Log[9, 3]", "1/2"),
    ("Log[2, 1/8]", "-3"),
    ("Log[1/2, 8]", "-3"),
    ("Log[1/2, 2]", "-1"),
    ("Log[2, Sqrt[2]]", "1/2"),
    ("Log[2, 4^(1/3)]", "2/3"),
    ("Log[2, 2]", "1"),
    ("Log[x, x]", "1"),
    ("Log[E, x]", "Log[x]"),
    ("Log[E, E^3]", "3"),
    ("Log[Sqrt[E], E]", "2"),
    ("Log[Pi, Pi^2]", "2"),
    ("Log[I, -1]", "2"),
    ("Log[x, 1]", "0"),
    ("Log[Infinity, 2]", "0"),
    ("Log[2, 6]", "Log[6]/Log[2]"),
    ("Log[3, 9/4]", "Log[9/4]/Log[3]"),
    ("Log[2, E]", "Log[2]^(-1)"),
    ("Log[2, -8]", "(I*Pi + Log[8])/Log[2]"),
    ("Log[-2, 4]", "Log[4]/(I*Pi + Log[2])"),
    ("Log[-1, 2]", "((-I)*Log[2])/Pi"),
    ("Log[x, x^2]", "Log[x^2]/Log[x]"),
    ("Log[2, 2^x]", "Log[2^x]/Log[2]"),
    ("Log[2^(1/3), 8]", "(3*Log[8])/Log[2]"),
    // Sin, Cos, Tan.
    // Exact values of Sin, Cos and Tan.
    ("Sin[Pi/12]", "(-1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Cos[Pi/12]", "(1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Tan[Pi/12]", "2 - Sqrt[3]"),
    ("Sin[Pi/10]", "(-1 + Sqrt[5])/4"),
    ("Cos[Pi/10]", "Sqrt[5/8 + Sqrt[5]/8]"),
    ("Tan[Pi/10]", "Sqrt[1 - 2/Sqrt[5]]"),
    ("Sin[Pi/6]", "1/2"),
    ("Cos[Pi/6]", "Sqrt[3]/2"),
    ("Tan[Pi/6]", "1/Sqrt[3]"),
    ("Sin[Pi/5]", "Sqrt[5/8 - Sqrt[5]/8]"),
    ("Cos[Pi/5]", "(1 + Sqrt[5])/4"),
    ("Tan[Pi/5]", "Sqrt[5 - 2*Sqrt[5]]"),
    ("Sin[Pi/4]", "1/Sqrt[2]"),
    ("Cos[Pi/4]", "1/Sqrt[2]"),
    ("Tan[Pi/4]", "1"),
    ("Sin[3 Pi/10]", "(1 + Sqrt[5])/4"),
    ("Cos[3 Pi/10]", "Sqrt[5/8 - Sqrt[5]/8]"),
    ("Tan[3 Pi/10]", "Sqrt[1 + 2/Sqrt[5]]"),
    ("Sin[Pi/3]", "Sqrt[3]/2"),
    ("Cos[Pi/3]", "1/2"),
    ("Tan[Pi/3]", "Sqrt[3]"),
    ("Sin[2 Pi/5]", "Sqrt[5/8 + Sqrt[5]/8]"),
    ("Cos[2 Pi/5]", "(-1 + Sqrt[5])/4"),
    ("Tan[2 Pi/5]", "Sqrt[5 + 2*Sqrt[5]]"),
    ("Sin[5 Pi/12]", "(1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Cos[5 Pi/12]", "(-1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Tan[5 Pi/12]", "2 + Sqrt[3]"),
    ("Sin[Pi/2]", "1"),
    ("Cos[Pi/2]", "0"),
    ("Sin[7 Pi/12]", "(1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Cos[7 Pi/12]", "-1/2*(-1 + Sqrt[3])/Sqrt[2]"),
    ("Tan[7 Pi/12]", "-2 - Sqrt[3]"),
    ("Sin[3 Pi/5]", "Sqrt[5/8 + Sqrt[5]/8]"),
    ("Cos[3 Pi/5]", "(1 - Sqrt[5])/4"),
    ("Tan[3 Pi/5]", "-Sqrt[5 + 2*Sqrt[5]]"),
    ("Sin[2 Pi/3]", "Sqrt[3]/2"),
    ("Cos[2 Pi/3]", "-1/2"),
    ("Tan[2 Pi/3]", "-Sqrt[3]"),
    ("Sin[7 Pi/10]", "(1 + Sqrt[5])/4"),
    ("Cos[7 Pi/10]", "-Sqrt[5/8 - Sqrt[5]/8]"),
    ("Tan[7 Pi/10]", "-Sqrt[1 + 2/Sqrt[5]]"),
    ("Sin[3 Pi/4]", "1/Sqrt[2]"),
    ("Cos[3 Pi/4]", "-(1/Sqrt[2])"),
    ("Tan[3 Pi/4]", "-1"),
    ("Sin[4 Pi/5]", "Sqrt[5/8 - Sqrt[5]/8]"),
    ("Cos[4 Pi/5]", "(-1 - Sqrt[5])/4"),
    ("Tan[4 Pi/5]", "-Sqrt[5 - 2*Sqrt[5]]"),
    ("Sin[5 Pi/6]", "1/2"),
    ("Cos[5 Pi/6]", "-1/2*Sqrt[3]"),
    ("Tan[5 Pi/6]", "-(1/Sqrt[3])"),
    ("Sin[9 Pi/10]", "(-1 + Sqrt[5])/4"),
    ("Cos[9 Pi/10]", "-Sqrt[5/8 + Sqrt[5]/8]"),
    ("Tan[9 Pi/10]", "-Sqrt[1 - 2/Sqrt[5]]"),
    ("Sin[11 Pi/12]", "(-1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Cos[11 Pi/12]", "-1/2*(1 + Sqrt[3])/Sqrt[2]"),
    ("Tan[11 Pi/12]", "-2 + Sqrt[3]"),
    ("Sin[Pi]", "0"),
    ("Cos[Pi]", "-1"),
    ("Tan[Pi]", "0"),
    ("Sin[13 Pi/12]", "-1/2*(-1 + Sqrt[3])/Sqrt[2]"),
    ("Cos[13 Pi/12]", "-1/2*(1 + Sqrt[3])/Sqrt[2]"),
    ("Tan[13 Pi/12]", "2 - Sqrt[3]"),
    ("Sin[11 Pi/10]", "(1 - Sqrt[5])/4"),
    ("Cos[11 Pi/10]", "-Sqrt[5/8 + Sqrt[5]/8]"),
    ("Tan[11 Pi/10]", "Sqrt[1 - 2/Sqrt[5]]"),
    ("Sin[7 Pi/6]", "-1/2"),
    ("Cos[7 Pi/6]", "-1/2*Sqrt[3]"),
    ("Tan[7 Pi/6]", "1/Sqrt[3]"),
    ("Sin[6 Pi/5]", "-Sqrt[5/8 - Sqrt[5]/8]"),
    ("Cos[6 Pi/5]", "(-1 - Sqrt[5])/4"),
    ("Tan[6 Pi/5]", "Sqrt[5 - 2*Sqrt[5]]"),
    ("Sin[5 Pi/4]", "-(1/Sqrt[2])"),
    ("Cos[5 Pi/4]", "-(1/Sqrt[2])"),
    ("Tan[5 Pi/4]", "1"),
    ("Sin[13 Pi/10]", "(-1 - Sqrt[5])/4"),
    ("Cos[13 Pi/10]", "-Sqrt[5/8 - Sqrt[5]/8]"),
    ("Tan[13 Pi/10]", "Sqrt[1 + 2/Sqrt[5]]"),
    ("Sin[4 Pi/3]", "-1/2*Sqrt[3]"),
    ("Cos[4 Pi/3]", "-1/2"),
    ("Tan[4 Pi/3]", "Sqrt[3]"),
    ("Sin[7 Pi/5]", "-Sqrt[5/8 + Sqrt[5]/8]"),
    ("Cos[7 Pi/5]", "(1 - Sqrt[5])/4"),
    ("Tan[7 Pi/5]", "Sqrt[5 + 2*Sqrt[5]]"),
    ("Sin[17 Pi/12]", "-1/2*(1 + Sqrt[3])/Sqrt[2]"),
    ("Cos[17 Pi/12]", "-1/2*(-1 + Sqrt[3])/Sqrt[2]"),
    ("Tan[17 Pi/12]", "2 + Sqrt[3]"),
    ("Sin[3 Pi/2]", "-1"),
    ("Cos[3 Pi/2]", "0"),
    ("Sin[19 Pi/12]", "-1/2*(1 + Sqrt[3])/Sqrt[2]"),
    ("Cos[19 Pi/12]", "(-1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Tan[19 Pi/12]", "-2 - Sqrt[3]"),
    ("Sin[8 Pi/5]", "-Sqrt[5/8 + Sqrt[5]/8]"),
    ("Cos[8 Pi/5]", "(-1 + Sqrt[5])/4"),
    ("Tan[8 Pi/5]", "-Sqrt[5 + 2*Sqrt[5]]"),
    ("Sin[5 Pi/3]", "-1/2*Sqrt[3]"),
    ("Cos[5 Pi/3]", "1/2"),
    ("Tan[5 Pi/3]", "-Sqrt[3]"),
    ("Sin[17 Pi/10]", "(-1 - Sqrt[5])/4"),
    ("Cos[17 Pi/10]", "Sqrt[5/8 - Sqrt[5]/8]"),
    ("Tan[17 Pi/10]", "-Sqrt[1 + 2/Sqrt[5]]"),
    ("Sin[7 Pi/4]", "-(1/Sqrt[2])"),
    ("Cos[7 Pi/4]", "1/Sqrt[2]"),
    ("Tan[7 Pi/4]", "-1"),
    ("Sin[9 Pi/5]", "-Sqrt[5/8 - Sqrt[5]/8]"),
    ("Cos[9 Pi/5]", "(1 + Sqrt[5])/4"),
    ("Tan[9 Pi/5]", "-Sqrt[5 - 2*Sqrt[5]]"),
    ("Sin[11 Pi/6]", "-1/2"),
    ("Cos[11 Pi/6]", "Sqrt[3]/2"),
    ("Tan[11 Pi/6]", "-(1/Sqrt[3])"),
    ("Sin[19 Pi/10]", "(1 - Sqrt[5])/4"),
    ("Cos[19 Pi/10]", "Sqrt[5/8 + Sqrt[5]/8]"),
    ("Tan[19 Pi/10]", "-Sqrt[1 - 2/Sqrt[5]]"),
    ("Sin[23 Pi/12]", "-1/2*(-1 + Sqrt[3])/Sqrt[2]"),
    ("Cos[23 Pi/12]", "(1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Tan[23 Pi/12]", "-2 + Sqrt[3]"),
    ("Sin[2 Pi]", "0"),
    ("Cos[2 Pi]", "1"),
    ("Tan[2 Pi]", "0"),
    ("Sin[0]", "0"),
    ("Cos[0]", "1"),
    ("Tan[0]", "0"),
    ("Cos[-Pi]", "-1"),
    ("Sin[7 Pi/2]", "-1"),
    ("Cos[-7 Pi/3]", "1/2"),
    ("Sin[Pi/12]", "(-1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Sin[-5 Pi/12]", "-1/2*(1 + Sqrt[3])/Sqrt[2]"),
    ("Sin[Pi/2 - Pi/12]", "(1 + Sqrt[3])/(2*Sqrt[2])"),
    ("Sin[Pi/7]", "Sin[Pi/7]"),
    ("Cos[Pi/7]", "Cos[Pi/7]"),
    ("Tan[Pi/7]", "Tan[Pi/7]"),
    ("Sin[Pi/8]", "Sin[Pi/8]"),
    ("Cos[Pi/8]", "Cos[Pi/8]"),
    ("Sin[Pi/9]", "Sin[Pi/9]"),
    ("Sin[Pi/15]", "Sin[Pi/15]"),
    ("Sin[Pi/16]", "Sin[Pi/16]"),
    ("Sin[Pi/24]", "Sin[Pi/24]"),
    ("Sin[2 Pi/7]", "Cos[(3*Pi)/14]"),
    ("Sin[5 Pi/7]", "Cos[(3*Pi)/14]"),
    ("Sin[4 Pi/7]", "Cos[Pi/14]"),
    ("Sin[8 Pi/7]", "-Sin[Pi/7]"),
    ("Sin[-Pi/7]", "-Sin[Pi/7]"),
    ("Sin[13 Pi/7]", "-Sin[Pi/7]"),
    ("Sin[15 Pi/7]", "Sin[Pi/7]"),
    ("Sin[100 Pi/7]", "Cos[(3*Pi)/14]"),
    ("Sin[10^30 Pi/7]", "-Sin[Pi/7]"),
    ("Cos[5 Pi/7]", "-Sin[(3*Pi)/14]"),
    ("Cos[3 Pi/7]", "Sin[Pi/14]"),
    ("Cos[4 Pi/7]", "-Sin[Pi/14]"),
    ("Cos[8 Pi/7]", "-Cos[Pi/7]"),
    ("Cos[-Pi/7]", "Cos[Pi/7]"),
    ("Sin[3 Pi/8]", "Cos[Pi/8]"),
    ("Cos[3 Pi/8]", "Sin[Pi/8]"),
    ("Sin[5 Pi/8]", "Cos[Pi/8]"),
    ("Tan[8 Pi/7]", "Tan[Pi/7]"),
    ("Sin[-x]", "-Sin[x]"),
    ("Cos[-x]", "Cos[x]"),
    ("Tan[-x]", "-Tan[x]"),
    ("Sin[-2 x]", "-Sin[2*x]"),
    ("Sin[-a b]", "-Sin[a*b]"),
    ("Sin[x - y]", "Sin[x - y]"),
    ("Sin[-x + y]", "-Sin[x - y]"),
    ("Sin[-x - y]", "-Sin[x + y]"),
    ("Cos[-x + y]", "Cos[x - y]"),
    ("Sin[-1 + x]", "-Sin[1 - x]"),
    ("Cos[-1 + x]", "Cos[1 - x]"),
    ("Sin[-1]", "-Sin[1]"),
    ("Sin[-1/2]", "-Sin[1/2]"),
    ("Sin[-Sqrt[2]]", "-Sin[Sqrt[2]]"),
    ("Sin[-1 - I]", "-Sin[1 + I]"),
    ("Sin[Pi x]", "Sin[Pi*x]"),
    ("Sin[-Pi x]", "-Sin[Pi*x]"),
    ("Sin[x + Pi]", "-Sin[x]"),
    ("Sin[x - Pi]", "-Sin[x]"),
    ("Sin[Pi - x]", "Sin[x]"),
    ("Sin[-x + Pi]", "Sin[x]"),
    ("Sin[x + Pi/2]", "Cos[x]"),
    ("Sin[x + 3 Pi/2]", "-Cos[x]"),
    ("Sin[x + 2 Pi]", "Sin[x]"),
    ("Sin[x + 5 Pi]", "-Sin[x]"),
    ("Sin[x + y + Pi]", "-Sin[x + y]"),
    ("Sin[2 Pi x + Pi]", "-Sin[2*Pi*x]"),
    ("Sin[x + Pi/3]", "Cos[Pi/6 - x]"),
    ("Sin[x + 2 Pi/3]", "Cos[Pi/6 + x]"),
    ("Sin[x + 3 Pi/4]", "Sin[Pi/4 - x]"),
    ("Sin[x + 5 Pi/7]", "Cos[(3*Pi)/14 + x]"),
    ("Sin[x + Pi/7]", "Sin[Pi/7 + x]"),
    ("Sin[x + Pi/12]", "Sin[Pi/12 + x]"),
    ("Sin[x + 8 Pi/7]", "-Sin[Pi/7 + x]"),
    ("Sin[10^30 Pi/7 + x]", "-Sin[Pi/7 + x]"),
    ("Sin[Pi/7 - a]", "-Sin[a - Pi/7]"),
    ("Sin[-Pi/7 + a]", "Sin[a - Pi/7]"),
    ("Sin[Pi/7 - z]", "Sin[Pi/7 - z]"),
    ("Sin[a - Pi/7]", "Sin[a - Pi/7]"),
    ("Sin[-Pi/7 - x]", "-Sin[Pi/7 + x]"),
    ("Cos[Pi/7 - a]", "Cos[a - Pi/7]"),
    ("Sin[Pi/3 - a]", "Cos[a + Pi/6]"),
    ("Sin[-Pi/3 + a]", "-Cos[a + Pi/6]"),
    ("Sin[Pi/6 - x]", "Sin[Pi/6 - x]"),
    ("Sin[x - Pi/6]", "-Sin[Pi/6 - x]"),
    ("Sin[x - Pi/3]", "-Cos[Pi/6 + x]"),
    ("Sin[-x - Pi/3]", "-Cos[Pi/6 - x]"),
    ("Sin[2 Pi/7 - x]", "Cos[(3*Pi)/14 + x]"),
    ("Sin[Pi/4 - x]", "Sin[Pi/4 - x]"),
    ("Sin[Pi/4 + x]", "Sin[Pi/4 + x]"),
    ("Sin[1 + Pi]", "-Sin[1]"),
    ("Sin[1 + Pi/2]", "Cos[1]"),
    ("Sin[Sqrt[2] + Pi/3]", "Cos[Sqrt[2] - Pi/6]"),
    ("Cos[x + Pi]", "-Cos[x]"),
    ("Cos[x + Pi/2]", "-Sin[x]"),
    ("Cos[Pi/2 - x]", "Sin[x]"),
    ("Cos[x + Pi/3]", "Sin[Pi/6 - x]"),
    ("Cos[x + 2 Pi/3]", "-Sin[Pi/6 + x]"),
    ("Cos[x + 5 Pi/7]", "-Sin[(3*Pi)/14 + x]"),
    ("Cos[x + Pi/7]", "Cos[Pi/7 + x]"),
    ("Cos[Pi/6 - x]", "Cos[Pi/6 - x]"),
    ("Cos[x - Pi/6]", "Cos[Pi/6 - x]"),
    ("Cos[Pi/4 + x]", "Cos[Pi/4 + x]"),
    ("Tan[x + Pi]", "Tan[x]"),
    ("Tan[x + 8 Pi/7]", "Tan[Pi/7 + x]"),
    ("Tan[x + 3 Pi/4]", "-Tan[Pi/4 - x]"),
    ("Sin[I Infinity]", "DirectedInfinity[I]"),
    ("Sin[-I Infinity]", "DirectedInfinity[-I]"),
    ("Cos[I Infinity]", "Infinity"),
    ("Tan[I Infinity]", "I"),
    ("Sin[Pi/2.]", "1."),
    ("Sin[0.5 Pi]", "1."),
    ("Sin[x + 1.5 Pi]", "Sin[4.71238898038469 + x]"),
    ("Sin[x]", "Sin[x]"),
    ("Sin[1]", "Sin[1]"),
    ("Cos[0.]", "1."),
    ("Tan[x]", "Tan[x]"),
    ("Sin[3.141592653589793]", "1.2246467991473532*^-16"),
    ("Sin[1.*^22]", "-0.8522008497671888"),
    ("Sin[1.*^300]", "-0.8178819121159085"),
    ("Tan[1.5707963267948966]", "1.633123935319537*^16"),
    ("Sin[1. + I]", "1.2984575814159773 + 0.6349639147847361*I"),
    ("Tan[1. + I]", "0.27175258531951174 + 1.0839233273386946*I"),
    ("Sin[0. + 1. I]", "0. + 1.1752011936438014*I"),
    ("Sin[{1., 2.}]", "{0.8414709848078965, 0.9092974268256817}"),
    // Inexact powers.
    ("2^0.5", "1.4142135623730951"),
    ("1^0.5", "1."),
    ("0^0.5", "0."),
    ("0.^0.5", "0."),
    ("(1/3)^0.5", "0.5773502691896257"),
    ("(-2)^2.", "4."),
    ("(-2.)^3.", "-8."),
    ("(-1)^0.5", "6.123233995736766*^-17 + 1.*I"),
    ("(-4.)^0.5", "1.2246467991473532*^-16 + 2.*I"),
    ("(-8.)^(1/3)", "1.0000000000000002 + 1.7320508075688772*I"),
    ("2^(1.5 I)", "0.5064610459029494 + 0.862262842167567*I"),
    ("2^(2. + 3. I)", "-1.947977671863125 + 3.493620327099486*I"),
    ("(1. + I)^0.5", "1.0986841134678098 + 0.45508986056222733*I"),
    ("I^0.5", "0.7071067811865476 + 0.7071067811865475*I"),
    ("2.`30^0.5", "1.4142135623730951"),
    ("x^1.5", "x^1.5"),
    ("2^0.", "1."),
    ("(2 x)^0.5", "1.4142135623730951*x^0.5"),
];

#[test]
fn values_as_in_mathematica() {
    let k = kernel(&[]);
    let wrong: Vec<String> = CASES
        .iter()
        .filter_map(|&(input, expected)| {
            let got = value(&k, input);
            (got != expected).then(|| format!("{input}: {got}, expected {expected}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Input, RT-Math's result and Mathematica 15's (on macOS, whose math
/// library is correctly rounded on these): the `libm` crate is within an
/// ulp but not always correctly rounded (RFC 0001, "Backend"); its `pow`
/// is off in about one case in ten. Phase 3 brings correctly rounded
/// values.
#[rustfmt::skip]
const DIFFERENCES: &[(&str, &str, &str)] = &[
    ("Exp[1.]", "2.7182818284590455", "2.718281828459045"),
    ("Exp[1. + 2. I]", "-1.1312043837568138 + 2.471726672004819*I",
        "-1.1312043837568135 + 2.4717266720048188*I"),
    ("Cos[1. + I]", "0.8337300251311492 - 0.9888977057628651*I",
        "0.8337300251311491 - 0.9888977057628651*I"),
    ("Tan[1. + 20. I]", "7.726035185161153*^-18 + 1.*I", "7.726035185161155*^-18 + 1.*I"),
    ("Sin[1.*^300 + 1. I]", "-1.2620577401517217 - 0.6761944455785777*I",
        "-1.2620577401517215 - 0.6761944455785777*I"),
    ("Log[2. + I, 3.]", "1.0249639296296749 - 0.5905441540968143*I",
        "1.024963929629675 - 0.5905441540968144*I"),
    ("2.^1.5", "2.82842712474619", "2.8284271247461903"),
    ("2.^1.5`30", "2.82842712474619", "2.8284271247461903"),
    ("2^(-0.5)", "0.7071067811865475", "0.7071067811865476"),
    ("2.^1000.5", "1.5153420044823243*^301", "1.5153420044823246*^301"),
    ("(-27.)^(2/3)", "-4.499999999999998 + 7.794228634059948*I",
        "-4.499999999999997 + 7.794228634059947*I"),
    // Mathematica's formula, |x|^y (cos πy + I sin πy), with libm's 2^2.5.
    ("(-2.)^2.5", "1.7319121124709865*^-15 + 5.65685424949238*I",
        "1.7319121124709869*^-15 + 5.656854249492381*I"),
    // Cot, Sinh, Cosh and Tanh are not available yet.
    ("Tan[5 Pi/7]", "-Tan[(2*Pi)/7]", "-Cot[(3*Pi)/14]"),
    ("Tan[4 Pi/7]", "-Tan[(3*Pi)/7]", "-Cot[Pi/14]"),
    ("Tan[x + Pi/3]", "Tan[Pi/3 + x]", "Cot[Pi/6 - x]"),
    ("Tan[x + Pi/2]", "Tan[Pi/2 + x]", "-Cot[x]"),
    ("Tan[x + 2 Pi/7]", "Tan[(2*Pi)/7 + x]", "Cot[(3*Pi)/14 - x]"),
    ("Tan[x + 5 Pi/7]", "-Tan[(2*Pi)/7 - x]", "-Cot[(3*Pi)/14 + x]"),
    ("Sin[I x]", "Sin[I*x]", "I*Sinh[x]"),
    ("Sin[-I x]", "-Sin[I*x]", "(-I)*Sinh[x]"),
    ("Sin[I]", "Sin[I]", "I*Sinh[1]"),
    ("Cos[I]", "Cos[I]", "Cosh[1]"),
    ("Tan[I x]", "Tan[I*x]", "I*Tanh[x]"),
    ("Sin[-2 I]", "-Sin[2*I]", "(-I)*Sinh[2]"),
    ("Sin[Pi + I]", "-Sin[I]", "(-I)*Sinh[1]"),
    ("Sin[Pi/2 + I x]", "Cos[I*x]", "Cosh[x]"),
    ("Sin[-1 + I]", "-Sin[1 - I]", "I*Sinh[1 + I]"),
    ("Sin[1 - I]", "Sin[1 - I]", "(-I)*Sinh[1 + I]"),
    // RT-Math's are the correctly rounded values here: Mathematica's
    // 10.^300 is the machine number after 1.*^300, and it takes the square
    // root of 10^400 another way.
    ("Sin[10.^300]", "-0.8178819121159085", "-0.40969266440590196"),
    ("(10^400)^0.5", "1.*^200", "1.000000000000022*^200"),
];

#[test]
fn differences_from_mathematica() {
    let k = kernel(&[]);
    for &(input, ours, _) in DIFFERENCES {
        assert_eq!(value(&k, input), ours, "{input}");
    }
}

/// Undefined values are failures (RFC 0002, deviation 4); big reals are
/// not available yet.
#[test]
fn undefined_and_unavailable_values_fail() {
    let k = kernel(&[]);
    let indet = |e: &str| format!("Infinity::indet: Indeterminate expression {e} encountered.");
    let infy = |e: &str| format!("Power::infy: Infinite expression {e} encountered.");
    let general_infy = |e: &str| format!("General::infy: Infinite expression {e} encountered.");
    let unavail = |e: &str| format!("General::unavail: {e} is not available in RT-Math yet.");
    for (input, message) in [
        ("Log[0.]", indet("Log[0.]")),
        ("Log[0. + 0. I]", indet("Log[0. + 0.*I]")),
        ("Log[0., 2.]", indet("Log[0., 2.]")),
        ("Log[2., 0.]", indet("Log[2., 0.]")),
        ("Log[1., 2.]", infy("Log[1., 2.]")),
        ("Log[1, 2]", infy("0^(-1)")),
        ("Log[1, 1]", indet("Log[1, 1]")),
        ("Log[0, 0]", indet("Log[0, 0]")),
        // Infinite values of finite arguments are limits (Mathematica:
        // -Infinity, 0, -Infinity and -Infinity/Log[x]).
        ("Log[0]", general_infy("Log[0]")),
        ("Log[0, 2]", general_infy("Log[0, 2]")),
        ("Log[2, 0]", general_infy("Log[2, 0]")),
        ("Log[x, 0]", general_infy("Log[x, 0]")),
        // Mathematica: ComplexInfinity.
        ("Tan[Pi/2]", general_infy("Tan[Pi/2]")),
        ("Tan[-Pi/2]", general_infy("Tan[-1/2*Pi]")),
        ("Tan[3 Pi/2]", general_infy("Tan[(3*Pi)/2]")),
        (
            "Sin[(1 + I) Infinity]",
            general_infy("Sin[DirectedInfinity[(1 + I)/Sqrt[2]]]"),
        ),
        // Mathematica: Interval[{-1, 1}], Interval[{-Infinity, Infinity}].
        ("Sin[Infinity]", unavail("Sin[Infinity]")),
        ("Cos[-Infinity]", unavail("Cos[-Infinity]")),
        ("Tan[Infinity]", unavail("Tan[Infinity]")),
        (
            "Exp[10.^300]",
            "General::ovfl: Overflow occurred in computation.".to_owned(),
        ),
        ("0^(-0.5)", infy("0^(-0.5)")),
        ("0.^(-1.5)", infy("0.^(-1.5)")),
        (
            "0^0.",
            "Power::indet: Indeterminate expression 0^0. encountered.".to_owned(),
        ),
        ("Sin[1.5`30]", unavail("Sin[1.5`30.]")),
        ("Exp[1.5`30]", unavail("Exp[1.5`30.]")),
        ("Log[2.`30]", unavail("Log[2.`30.]")),
        ("Log[2, 8.`30]", unavail("Log[2, 8.`30.]")),
        ("2^1.5`30", unavail("2^1.5`30.")),
        (
            "Log[2., 10^400]",
            unavail(&format!("Log[2., 1{}]", "0".repeat(400))),
        ),
        (
            "Exp[]",
            "Exp::argx: Exp called with 0 arguments; 1 argument is expected.".to_owned(),
        ),
        (
            "Sin[1, 2]",
            "Sin::argx: Sin called with 2 arguments; 1 argument is expected.".to_owned(),
        ),
        (
            "Log[a, b, c]",
            "Log::argt: Log called with 3 arguments; 1 or 2 arguments are expected.".to_owned(),
        ),
    ] {
        assert_eq!(messages(&k, input), [message.as_str()], "{input}");
        assert!(value(&k, input).starts_with("Failure["), "{input}");
    }
}

/// Failures in arguments make the value a failure (`NumericFunction`), and
/// lists thread (`Listable`).
#[test]
fn attributes_as_in_mathematica() {
    let k = kernel(&[]);
    assert_eq!(
        value(&k, "Attributes[{Exp, Log, Sin, Cos, Tan}]"),
        "{{Listable, NumericFunction, Protected, ReadProtected}, \
         {Listable, NumericFunction, Protected}, {Listable, NumericFunction, Protected}, \
         {Listable, NumericFunction, Protected}, {Listable, NumericFunction, Protected}}"
    );
    assert!(value(&k, "Sin[Log[0.]]").starts_with("Failure[\"indet\""));
    assert_eq!(value(&k, "Log[x, 0.]").get(..15), Some("Failure[\"indet\""));
}

/// Over a list of inexact numbers the values are computed at once, without
/// a call per element (`Evaluator::elementwise`): the same values as one by
/// one, and the general way wherever it differs.
#[test]
fn lists_of_numbers_take_the_same_values() {
    let k = kernel(&[]);
    let elements = ["0.5", "-2.", "1. + I", "30.", "0.", "1.*^300"];
    for f in ["Exp", "Log", "Sin", "Cos", "Tan"] {
        let elements = if f == "Exp" {
            &elements[..5]
        } else {
            &elements[..]
        };
        let calls: Vec<String> = elements.iter().map(|x| format!("{f}[{x}]")).collect();
        let one_by_one = value(&k, &format!("{{{}}}", calls.join(", ")));
        let list = format!("{f}[{{{}}}]", elements.join(", "));
        assert_eq!(value(&k, &list), one_by_one, "{f}");
    }
    // Exact numbers and symbols among them take the general way.
    assert_eq!(value(&k, "Sin[{0., x, 0}]"), "{0., Sin[x], 0}");
    // So does an element without a value, which fails as before.
    assert_eq!(
        messages(&k, "Log[{1., 0.}]"),
        ["Infinity::indet: Indeterminate expression Log[0.] encountered."]
    );
    assert!(value(&k, "Sin[{1., 1.5`30}]").starts_with("{0.8414709848078965, Failure[\"unavail\""));
    // Definitions of the function apply to each element, as in
    // Mathematica: {7, 0.24740395925452294} and {7, Sin[x], Sin[2]}.
    let k = kernel(&["Unprotect[Sin]; Sin[0.5] = 7"]);
    assert_eq!(value(&k, "Sin[{0.5, 0.25}]"), "{7, 0.24740395925452294}");
    assert_eq!(value(&k, "Sin[{0.5, x, 2}]"), "{7, Sin[x], Sin[2]}");
}
