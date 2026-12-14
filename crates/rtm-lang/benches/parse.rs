// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Benchmarks of `rtm-lang`: the lexer, the parser, name resolution and
//! the printers, on text shaped like what RT-Math reads: a large amplitude
//! as Mathematica writes it, numeric data, and a package's definitions.
//!
//! Building the amplitude straight from the `Expr` API is timed too: it is
//! the least any parser must spend, so it shows what reading the text adds.
//!
//! Results, and Mathematica's times on the same text, are in RFC 0002
//! ("Parser implementation", "Performance").

use std::hint::black_box;

use divan::counter::BytesCount;
use divan::{AllocProfiler, Bencher};
use rtm_core::{Expr, SymbolId, system};
use rtm_lang::lexer::{Lexer, TokenKind};
use rtm_lang::{Contexts, Parser, full_form, input_form, parse};
use rtm_num::{Integer, Rational, Real};

#[global_allocator]
static ALLOC: AllocProfiler = AllocProfiler::system();

fn main() {
    divan::main();
}

fn sym(name: &str) -> Expr {
    Expr::symbol(SymbolId::intern(&format!("Global`{name}")).unwrap())
}

fn call(head: SymbolId, args: impl IntoIterator<Item = Expr>) -> Expr {
    Expr::normal(head, args)
}

fn power(base: Expr, exponent: i64) -> Expr {
    call(system::Power, [base, Expr::from(exponent)])
}

/// Terms in the amplitude.
const TERMS: usize = 20_000;

/// A sum of [`TERMS`] terms shaped like a one-loop amplitude: a rational or
/// machine-real coefficient, scalar products to small powers, masses,
/// propagator denominators and now and then a square root or a
/// Levi-Civita tensor.
fn amplitude() -> Expr {
    let (s, t, mt, mb) = (sym("s"), sym("t"), sym("mt"), sym("mb"));
    let momenta: Vec<Expr> = ["p1", "p2", "p3", "k1"].map(sym).into();
    let sp = SymbolId::intern("Global`SP").unwrap();
    let eps = SymbolId::intern("Global`Eps").unwrap();
    let terms = (0..TERMS).map(|i| {
        let r = (i * 7919) % 100_003;
        let coefficient = match i % 3 {
            0 => Expr::from(r as i64 - 50_000),
            1 => Expr::number(
                Rational::new(
                    Integer::from(r as i64 - 50_000),
                    Integer::from(i as i64 % 97 + 2),
                )
                .unwrap(),
            ),
            _ => Expr::number(Real::from_f64((r as f64 - 50_000.0) / 7.0).unwrap()),
        };
        let a = momenta[i % 4].clone();
        let b = momenta[(i / 4) % 4].clone();
        let mass = if i % 2 == 0 { mt.clone() } else { mb.clone() };
        let mut factors = vec![
            coefficient,
            power(call(sp, [a, b]), (i % 3) as i64 + 1),
            power(mass.clone(), 2),
            power(
                call(
                    system::Plus,
                    [
                        s.clone(),
                        call(system::Times, [Expr::from(-1), power(mass, 2)]),
                    ],
                ),
                -((i % 2) as i64) - 1,
            ),
        ];
        if i % 5 == 0 {
            let half = Expr::number(Rational::new(Integer::from(1), Integer::from(2)).unwrap());
            factors.push(call(system::Power, [t.clone(), half]));
        }
        if i % 7 == 0 {
            factors.push(call(eps, momenta.iter().cloned()));
        }
        call(system::Times, factors)
    });
    call(system::Plus, terms)
}

fn input_form_text() -> String {
    input_form(&amplitude(), &Contexts::default()).to_string()
}

fn full_form_text() -> String {
    full_form(&amplitude(), &Contexts::default()).to_string()
}

/// A list of numbers: integers, machine reals, big integers and reals with
/// a precision, as in a table of numeric results.
fn numbers_text() -> String {
    let items: Vec<String> = (0..TERMS)
        .map(|i| {
            let r = (i * 7919) % 100_003;
            match i % 4 {
                0 => format!("{}", r as i64 - 50_000),
                1 => format!("{:?}", (r as f64 - 50_000.0) / 7.0),
                2 => format!("{r}{r}{r}{r}{r}"),
                _ => format!("{r}.{r}`30*^-{}", i % 40),
            }
        })
        .collect();
    format!("{{{}}}", items.join(", "))
}

/// Short definitions, one per line, as in a package.
fn definitions_text() -> String {
    (0..TERMS / 10)
        .map(|i| {
            format!(
                "f{i}[x_, y_:1] := x^{} + y/({i} - x) // Simplify\n",
                i % 5 + 2
            )
        })
        .collect()
}

/// `1 + x*(2 + x*(3 + ...))` as deep as the parser allows.
fn horner_text() -> String {
    let depth = rtm_lang::MAX_DEPTH / 3;
    let mut text: String = (1..=depth).map(|k| format!("{k} + x*(")).collect();
    text.push('0');
    text.push_str(&")".repeat(depth));
    text
}

/// The lexer alone.
mod lex {
    use super::*;

    fn tokens(src: &str) -> usize {
        let mut lexer = Lexer::new(src);
        let mut n = 0;
        while lexer.next_token().unwrap().kind != TokenKind::Eof {
            n += 1;
        }
        n
    }

    /// Every token of the amplitude in `InputForm`.
    #[divan::bench]
    fn amplitude_input_form(b: Bencher) {
        let src = input_form_text();
        b.counter(BytesCount::of_str(&src))
            .bench_local(|| tokens(black_box(&src)));
    }

    /// Every token of the numeric data: mostly number literals.
    #[divan::bench]
    fn numbers(b: Bencher) {
        let src = numbers_text();
        b.counter(BytesCount::of_str(&src))
            .bench_local(|| tokens(black_box(&src)));
    }
}

/// Text to expressions.
mod read {
    use super::*;

    /// The amplitude built from the `Expr` API, with no text: the floor for
    /// the two benchmarks below.
    #[divan::bench]
    fn amplitude_built(b: Bencher) {
        b.bench_local(amplitude);
    }

    /// The amplitude in `InputForm`, as Mathematica writes it.
    #[divan::bench]
    fn amplitude_input_form(b: Bencher) {
        let src = input_form_text();
        let ctx = Contexts::default();
        b.counter(BytesCount::of_str(&src))
            .bench_local(|| parse(black_box(&src), &ctx).unwrap());
    }

    /// The amplitude in `InputForm`, recording the span of every node
    /// (`Parser::with_spans`), as for a file whose messages point into it.
    #[divan::bench]
    fn amplitude_input_form_spans(b: Bencher) {
        let src = input_form_text();
        let ctx = Contexts::default();
        b.counter(BytesCount::of_str(&src)).bench_local(|| {
            Parser::new(black_box(&src))
                .with_spans()
                .next_statement(&ctx)
                .unwrap()
                .unwrap()
        });
    }

    /// The amplitude in `FullForm`.
    #[divan::bench]
    fn amplitude_full_form(b: Bencher) {
        let src = full_form_text();
        let ctx = Contexts::default();
        b.counter(BytesCount::of_str(&src))
            .bench_local(|| parse(black_box(&src), &ctx).unwrap());
    }

    /// The numeric data.
    #[divan::bench]
    fn numbers(b: Bencher) {
        let src = numbers_text();
        let ctx = Contexts::default();
        b.counter(BytesCount::of_str(&src))
            .bench_local(|| parse(black_box(&src), &ctx).unwrap());
    }

    /// The definitions, statement by statement.
    #[divan::bench]
    fn definitions(b: Bencher) {
        let src = definitions_text();
        let ctx = Contexts::default();
        b.counter(BytesCount::of_str(&src)).bench_local(|| {
            let mut parser = Parser::new(black_box(&src));
            let mut n = 0;
            while let Some(statement) = parser.next_statement(&ctx) {
                statement.unwrap();
                n += 1;
            }
            n
        });
    }

    /// One Horner form, nested close to the limit.
    #[divan::bench]
    fn horner(b: Bencher) {
        let src = horner_text();
        let ctx = Contexts::default();
        b.counter(BytesCount::of_str(&src))
            .bench_local(|| parse(black_box(&src), &ctx).unwrap());
    }
}

/// Expressions to text.
mod write {
    use super::*;

    /// The amplitude in `FullForm`.
    #[divan::bench]
    fn amplitude_full_form(b: Bencher) {
        let e = amplitude();
        let ctx = Contexts::default();
        let bytes = full_form_text().len();
        b.counter(BytesCount::new(bytes))
            .bench_local(|| full_form(black_box(&e), &ctx).to_string());
    }

    /// The amplitude in `InputForm`.
    #[divan::bench]
    fn amplitude_input_form(b: Bencher) {
        let e = amplitude();
        let ctx = Contexts::default();
        let bytes = input_form_text().len();
        b.counter(BytesCount::new(bytes))
            .bench_local(|| input_form(black_box(&e), &ctx).to_string());
    }
}

/// Finding the symbol a name stands for, once per symbol token.
mod resolve {
    use super::*;

    /// A name in ``System` ``, the first context on the path.
    #[divan::bench]
    fn system_name(b: Bencher) {
        let ctx = Contexts::default();
        b.bench_local(|| ctx.resolve(black_box("Plus")).unwrap());
    }

    /// A name in ``Global` ``, found after ``System` `` misses.
    #[divan::bench]
    fn global_name(b: Bencher) {
        let ctx = Contexts::default();
        sym("mt");
        b.bench_local(|| ctx.resolve(black_box("mt")).unwrap());
    }

    /// A full name, looked up directly.
    #[divan::bench]
    fn full_name(b: Bencher) {
        let ctx = Contexts::default();
        sym("mt");
        b.bench_local(|| ctx.resolve(black_box("Global`mt")).unwrap());
    }
}
