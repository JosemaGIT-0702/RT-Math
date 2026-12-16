// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parser and printers for the RT-Math language (Wolfram-like syntax).
//!
//! This crate turns text into expressions and expressions back into text:
//! it reads what a user types or a file holds, and writes `FullForm`,
//! `InputForm` and `TeXForm`. It does not evaluate: `2/3` reads as
//! `Times[2, Power[3, -1]]`, and making the rational number is the
//! evaluator's job, as in Mathematica. The design is RFC 0002 ("Language
//! syntax", section "Parser implementation"); expressions come from
//! `rtm-core` and number literals are read by `rtm-num`.
//!
//! # The pieces
//!
//! | Item | What it does |
//! |---|---|
//! | [`Parser`] | reads statements one at a time, each as a [`Parsed`]: the expression, its [`Span`] and its [`Warning`]s |
//! | [`parse`] | reads text that holds exactly one statement |
//! | [`Spans`] | where each node of a statement was written, when the [`Parser`] is made [`with_spans`](Parser::with_spans) |
//! | [`Contexts`] | `$Context` and `$ContextPath`: which symbol a name such as `x` stands for |
//! | [`ParseError`] | the first error, with its [`ErrorKind`] and span, and whether more input could complete the text |
//! | [`Warning`], [`WarningKind`] | text that reads, but probably not as meant |
//! | [`full_form`], [`input_form`], [`tex_form`] | printers, as [`Display`](core::fmt::Display) values |
//! | [`lexer`] | the tokens, for tools such as syntax highlighters |
//!
//! A read-evaluate-print loop reads one statement at a time, asks for
//! another line when the input is incomplete, and shows warnings next to
//! the result:
//!
//! ```
//! use rtm_lang::{Contexts, Parser, WarningKind, full_form, input_form, parse};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let ctx = Contexts::default();
//! let src = "f[x_] := x^2 + 1\n{f[a,], (b\n c)}";
//! let mut parser = Parser::new(src);
//!
//! let definition = parser.next_statement(&ctx).unwrap()?;
//! assert_eq!(
//!     full_form(&definition.expr, &ctx).to_string(),
//!     "SetDelayed[f[Pattern[x, Blank[]]], Plus[Power[x, 2], 1]]"
//! );
//!
//! // Inside brackets a line break is a space, so this is one statement.
//! let list = parser.next_statement(&ctx).unwrap()?;
//! assert_eq!(input_form(&list.expr, &ctx).to_string(), "{f[a, Null], b*c}");
//! let kinds: Vec<_> = list.warnings.iter().map(|w| w.kind()).collect();
//! assert_eq!(kinds, [WarningKind::EmptyArgument, WarningKind::LineBreakProduct]);
//! assert_eq!(list.warnings[1].span().line_col(src), (2, 11));
//! assert!(parser.next_statement(&ctx).is_none());
//!
//! // An unclosed bracket asks for more input rather than failing.
//! assert!(parse("f[x,", &ctx).unwrap_err().is_incomplete());
//! assert!(!parse("f[x,]]", &ctx).unwrap_err().is_incomplete());
//! # Ok(())
//! # }
//! ```
//!
//! # Reading
//!
//! The parser reads every plain-text operator of the Wolfram Language, with
//! Mathematica's precedences, plus the Unicode forms of RFC 0002's named
//! characters (`→`, `∈`, `∂`, Greek letters, …). It follows Mathematica
//! (checked with Mathematica 15) except where listed below:
//!
//! - **Statements.** Outside brackets a line break ends a statement once
//!   the expression is complete: `a` ⏎ `+ b` is two statements, `a +` ⏎ `b`
//!   is one. Inside brackets a line break is a space.
//! - **Names** are resolved while reading, with the [`Contexts`] given for
//!   each statement, so a statement such as `BeginPackage[...]`, once
//!   evaluated, changes how the next one reads. A short name is the first
//!   existing symbol on `$ContextPath`, otherwise a symbol in `$Context`,
//!   new if need be ([`Contexts::resolve`]).
//! - **No evaluation.** Parentheses keep their grouping (`(a + b) + c` is
//!   `Plus[Plus[a, b], c]`), `a/b` is `Times[a, Power[b, -1]]`, and the
//!   text `Rational[1, 3]` stays an expression until evaluated. Runs of
//!   comparisons become one expression (`a < b <= c` is
//!   `Inequality[a, Less, b, LessEqual, c]`), as in Mathematica.
//! - **Errors.** Reading stops at the first error. Incomplete input (an
//!   unclosed bracket, string or comment, or an operator still waiting for
//!   its operand, `a +`) is marked as such
//!   ([`ParseError::is_incomplete`]).
//! - **Warnings** never change what the text reads as. There are two, named
//!   as in Mathematica: an empty argument read as `Null` (`f[a,]`,
//!   `Syntax::com`), and factors on separate lines inside brackets read as
//!   a product (`(a` ⏎ `b)`, `Syntax::newl`, deviation 6). `InputForm`
//!   text never gives either.
//! - **Nesting** is limited to [`MAX_DEPTH`] (512) levels, enough for
//!   anything Mathematica's own parser reads; the parser is recursive, and
//!   the limit keeps it within a 2 MiB thread stack.
//!
//! # Printing
//!
//! The printers write a symbol by its short name when reading that name
//! back with the same [`Contexts`] gives the same symbol, and by its full
//! name otherwise. They use no recursion, so expressions of any depth
//! print.
//!
//! - **`FullForm`** writes every normal expression as `head[args]`. Reading
//!   the text back gives the same expression, except that rationals,
//!   complex numbers and associations come back as the expressions
//!   `Rational[n, d]`, `Complex[re, im]` and `Association[rule, ...]`, as
//!   in Mathematica.
//! - **`InputForm`** writes operators, as Mathematica does. Reading the
//!   text back gives an expression that evaluates to the same one, but not
//!   always the same tree: `1/3` reads back as `Times[1, Power[3, -1]]`,
//!   `1 + 2*I` as `Plus[1, Times[2, I]]`, `<|a -> 1|>` as `Association[a
//!   -> 1]`, `Sqrt[x]` as itself rather than `Power[x, 1/2]`, `%` as
//!   `Out[]`, `-Infinity` as `Times[-1, DirectedInfinity[1]]`. As in
//!   Mathematica, `DirectedInfinity[1]`, `DirectedInfinity[-1]` and
//!   `DirectedInfinity[]` print as `Infinity`, `-Infinity` and
//!   `ComplexInfinity`. Only an association prints as `<|...|>`: the normal
//!   expression `Association[a -> 1]` (held, never evaluated) stays a call,
//!   as in Mathematica.
//! - **`TeXForm`** writes LaTeX math for pasting into a paper, in the
//!   notation of Mathematica's `TeXForm`: `\frac{a+b}{c d}`, `\sqrt[3]{x}`,
//!   `f(x)`, `\{a,b\}`, `\pi`, `a\to b`, `\text{x$\_$}`. The text is not
//!   read back: it needs `amsmath`, and `amssymb` for a few letters.
//!
//! `InputForm` and `TeXForm` print the terms of a sum and the factors of a
//! product in the user order, `Sort`'s ([`rtm_core::Expr::user_cmp`]), when they are
//! in the canonical order the evaluator stores them in: an evaluated
//! `x^2 + c + 1 + x` prints as `1 + c + x + x^2`, as in Mathematica.
//! Arguments in another order come from an unevaluated expression and
//! print as they are (`Hold[b + a]`), also as in Mathematica.
//!
//! # Differences from Mathematica
//!
//! Reading (RFC 0002, "Deliberate deviations"):
//!
//! - **One rule for minus signs** (deviation 12): before a number the sign
//!   makes a negative number; before a product or quotient that starts with
//!   a number it negates that number; otherwise it is a factor -1. So
//!   `a - 2 b` is `Plus[a, Times[-2, b]]` (Mathematica:
//!   `Plus[a, Times[-1, 2, b]]`) and `-a b` is `Times[-1, a, b]`
//!   (Mathematica: `Times[Times[-1, a], b]`), the same terms as `-2 b` and
//!   `c - a b`. A sign never goes into a power or through parentheses:
//!   `-(2)` is `Times[-1, 2]` (Mathematica: `-2`).
//! - **`∂_x f` is `D[f, x]`** (deviation 14): plain text for Mathematica's
//!   2D `∂` with a subscript, which has no plain-text form there.
//!   `∂_{x, y} f` is `D[f, x, y]`.
//! - `→` and `⧴` read as `Rule` and `RuleDelayed` (Mathematica: `→` is
//!   `RightArrow`). `∞` and `°` never join a name (`a∞b` is a product).
//!   Inside a string, an unknown named character such as `\[Bullet]` stays
//!   as that text instead of being an error.
//! - `a.-b` is `Dot[a, Times[-1, b]]` (Mathematica: a syntax error), and
//!   `a[ [1] ]`, with spaces between the brackets, is an error (Mathematica:
//!   `Part[a, 1]`).
//!
//! Printing:
//!
//! - **Nested `Flat` heads print flat** (deviation 13): `Plus[Plus[a, b], c]`
//!   is `a + b + c` (Mathematica: `(a + b) + c`). A leading -1 needs no
//!   parentheses: `Times[-1, a, b]` is `-a*b` (Mathematica: `-(a*b)`).
//! - No stray spaces: `!a`, `#1 + 1 &`, `a;` (Mathematica: ` !a`,
//!   `#1 + 1 & `, `a; `).
//! - Characters beyond ASCII are written as themselves (`α`; Mathematica:
//!   `\[Alpha]`). Both read back the same.
//! - Where Mathematica's text reads back as something else, RT-Math writes
//!   other text: in `FullForm` ``(-1.5`)[x]`` (Mathematica: ``-1.5`[x]``,
//!   which reads as ``Times[-1, 1.5`[x]]``); in `InputForm` `a . 1. ..`
//!   (Mathematica: `a . 1...`, which reads as `RepeatedNull`), `-(--a)`
//!   (Mathematica: `---a`) and `SlotSequence["a"]` (Mathematica: `##a`,
//!   which reads as `##1*a`).
//! - An unevaluated sum or product that happens to be in the canonical
//!   order prints in the user order, as if evaluated: `Hold[Plus[a,
//!   Times[-1, 2]]]` is `Hold[-1*2 + a]` (Mathematica: `Hold[a - 2]`).
//!
//! In `TeXForm` (RFC 0002, `TeXForm`), the same notation, so the text
//! typesets as Mathematica's does, with these differences:
//!
//! - No spaces TeX ignores: `\pi r^2` (Mathematica: `\pi  r^2`). Nested
//!   `Flat` heads print flat, as above.
//! - Sums and products are in the user order, as in `InputForm`:
//!   `1+x+x^2` and `(a+b) \pi` (Mathematica: the descending order of
//!   `TraditionalForm`, `x^2+x+1` and `\pi (a+b)`).
//! - Multi-letter names are `\mathit{xy}`, and ``System` `` names upright,
//!   `\mathrm{Hold}[x]` (Mathematica: `\text{xy}`, `\text{Hold}[x]`).
//! - Reals keep every digit (Mathematica: six for machine reals), with no
//!   thin space after a machine real in a sum: `1.5+x`, `1.+2. i`
//!   (Mathematica: `1.5\, +x`, `1.\, +2. i`).
//! - Associations are `\langle|a\to 1,b:\to x^2|\rangle`, growing around
//!   tall contents as list braces do (Mathematica: the private-use
//!   characters `\unicode{f113}` and `\unicode{f114}`, which no TeX font
//!   has).
//! - Text that does not typeset, or typesets as something else, is
//!   replaced: `x\mapsto x^2` and `a\leftrightarrow b` (Mathematica:
//!   `\unicode{...}`, which only MathJax reads), `2\ 3.5` (Mathematica:
//!   `2 3.5`, which reads 23.5), `\left(1.5\times 10^{20}\right)^2`
//!   (Mathematica: a double superscript).
//! - Where Mathematica's text is unclear, it is clearer: `(a\&) b`
//!   (Mathematica: `a\& b`), `-\frac{a}{3}` for `a (-1/3)` (Mathematica:
//!   `\frac{1}{3} a (-1)`), `x (-2 i)` and `x^{i/2}` (Mathematica:
//!   `x (-2) i`, `x^{1 i/2}`).
//!
//! ```
//! use rtm_lang::{Contexts, full_form, input_form, parse, tex_form};
//!
//! let ctx = Contexts::default();
//! let full = |text| full_form(&parse(text, &ctx).unwrap(), &ctx).to_string();
//! let input = |text| input_form(&parse(text, &ctx).unwrap(), &ctx).to_string();
//! assert_eq!(full("a - 2 b"), "Plus[a, Times[-2, b]]");
//! assert_eq!(full("-a b"), "Times[-1, a, b]");
//! assert_eq!(full("∂_x f^2"), "D[Power[f, 2], x]");
//! assert_eq!(full("a → b"), "Rule[a, b]");
//! assert_eq!(input("(a + b) + c"), "a + b + c");
//! assert_eq!(input("-(a b)"), "-a*b");
//! assert_eq!(input("#1 + 1 &"), "#1 + 1 &");
//!
//! let tex = |text| tex_form(&parse(text, &ctx).unwrap(), &ctx).to_string();
//! assert_eq!(tex("(a + b)/(c d)"), r"\frac{a+b}{c d}");
//! assert_eq!(tex("f[x_] := Sqrt[x]/mu^2"), r"f(\text{x$\_$})\text{:=}\frac{\sqrt{x}}{\mu^2}");
//! ```
//!
//! # Not yet
//!
//! - Box syntax (`\(...\)`).
//! - More Unicode operators (`≤`, `≥`, `≠`, …) and named characters.
//! - Function notations in `TeXForm` (`\sin(x)`, `J_n(x)`,
//!   `\frac{\partial f}{\partial x}`): each crate that defines a function
//!   will register its notation with it, so a plugin's functions print as
//!   well as built-in ones. Until then `Sin[x]` is `\mathrm{Sin}[x]` and
//!   `D[f, x]` is `\mathrm{D}[f,x]`, like every ``System` `` function.
//! - A warning for `Sin (x)`, which reads as `Sin*x`: with the evaluator's
//!   typo warnings (deviation 5), since whether a symbol is a function is
//!   the evaluator's to know.
//! - Data-only reading and the conversions for Wolfram data (`C[n]`,
//!   `ComplexInfinity`, …): with `Get` and `Import`.
//!
//! # Performance
//!
//! `cargo bench -p rtm-lang` reads and writes a 20 000-term sum shaped like
//! an amplitude (Apple Silicon, release build). It reads in 43 ms from
//! `InputForm` (0.99 MB) and in 66 ms from `FullForm` (2.2 MB), and is
//! written in 26 ms and 11 ms; Mathematica 15 on the same text takes 68,
//! 127, 42 and 190 ms. Numeric data reads at 70 MB/s. Building the same
//! sum from the `Expr` API takes 6 ms. Recording the span of every node
//! makes reading `InputForm` take 62 ms; a parser that does not record
//! them is compiled without that code.

#![warn(missing_docs)]

mod chars;
mod context;
mod error;
pub mod lexer;
mod ops;
mod parser;
mod print;
mod span;
mod warning;

pub use context::{Contexts, InvalidContext};
pub use error::{ErrorKind, ParseError, Unclosed};
pub use parser::{MAX_DEPTH, Parsed, Parser, parse};
pub use print::{FullForm, InputForm, TeXForm, full_form, input_form, tex_form};
pub use span::{Span, Spans};
pub use warning::{Warning, WarningKind};
