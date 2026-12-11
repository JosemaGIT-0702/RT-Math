// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `TeXForm`: expressions as LaTeX math, in the notation of Mathematica's
//! `TeXForm` (RFC 0002, "Parser implementation", `TeXForm`).
//!
//! The text typesets as Mathematica's does (checked 2026-12-11), with these
//! differences:
//!
//! - No spaces TeX ignores: `\pi r^2`, where Mathematica writes `\pi  r^2`.
//! - Multi-letter names are `\mathit{xy}` and ``System` `` names
//!   `\mathrm{Hold}`, where Mathematica writes `\text{xy}`.
//! - Nested `Flat` heads print flattened (deviation 13).
//! - Reals keep every digit: Mathematica rounds machine reals to six.
//! - Text that does not typeset, or typesets as something else, is
//!   replaced: `2\ 3.5` where Mathematica writes `2 3.5` (which reads 23.5),
//!   `1.5\times 10^{-20}` where it writes text, and
//!   `\left(1.5\times 10^{20}\right)^2` where it writes a double superscript.
//! - Function notations (`\sin(x)`, `J_n(x)`) come from the crates that
//!   define the functions; so far only arithmetic, `Sqrt`, lists and the
//!   constants have theirs.

use core::fmt;

use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_num::{Integer, Number, Real};

use super::ShortNames;
use super::input_form::{flatten, negate_product};
use crate::context::Contexts;

#[cfg(test)]
mod tests;

/// An expression in `TeXForm`: LaTeX math in Mathematica's notation, for
/// pasting into a paper (`\frac{a+b}{c d}`, `\sqrt[3]{x}`, `f(x)`).
///
/// Unlike `FullForm` and `InputForm` the text is not read back: several
/// expressions can look the same (`f(x)` is `f[x]`, and also `f*(x)`
/// written with parentheses). See the module documentation for where the
/// text differs from Mathematica's. It needs the `amsmath` package, and
/// `amssymb` for a few Greek letters (`\digamma`, `\varkappa`).
///
/// ```
/// use rtm_lang::{Contexts, parse, tex_form};
///
/// let ctx = Contexts::default();
/// let tex = |text| tex_form(&parse(text, &ctx).unwrap(), &ctx).to_string();
/// assert_eq!(tex("(a + b)/(2 c) - Sqrt[x]"), r"\frac{a+b}{2 c}-\sqrt{x}");
/// assert_eq!(tex("f[x/y]^2 + E^(-x^2)"), r"f\left(\frac{x}{y}\right)^2+e^{-x^2}");
/// assert_eq!(tex("alpha + xy"), r"\alpha+\mathit{xy}");
/// ```
pub fn tex_form<'a>(expr: &'a Expr, ctx: &'a Contexts) -> TeXForm<'a> {
    TeXForm { expr, ctx }
}

/// The [`Display`](fmt::Display) of an expression in `TeXForm`; see
/// [`tex_form`].
#[derive(Debug, Clone, Copy)]
pub struct TeXForm<'a> {
    expr: &'a Expr,
    ctx: &'a Contexts,
}

impl fmt::Display for TeXForm<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // As in `InputForm`, pieces still to write, the next one last. The
        // text is collected first: whether a bracket is written `(` or
        // `\left(` depends on what comes before its partner.
        let mut stack = vec![Piece::Expr(self.expr.clone(), 0)];
        let mut names = ShortNames::new(self.ctx);
        let mut out = Writer::default();
        while let Some(piece) = stack.pop() {
            match piece {
                Piece::Expr(expr, min) => {
                    let layout = layout(&expr, &mut names);
                    let parens = layout.prec < min;
                    if parens {
                        stack.push(Piece::Close(Bracket::Paren));
                    }
                    stack.extend(layout.pieces.into_iter().rev());
                    if parens {
                        stack.push(Piece::Open(Bracket::Paren));
                    }
                }
                Piece::Str(s) => out.text(s),
                Piece::Text(s) => out.text(&s),
                Piece::Open(bracket) => out.open(bracket),
                Piece::Close(bracket) => out.close(bracket),
                Piece::Tall => out.tall(),
                Piece::Space => out.space(),
            }
        }
        f.write_str(&out.finish())
    }
}

// --- Precedences --------------------------------------------------------------

// How tightly each printed form binds; an operand that binds less tightly
// than its place requires is put in parentheses. The values are those of
// `InputForm` where the forms are the same.

/// Symbols, strings, non-negative numbers, lists, roots.
const ATOM: u16 = u16::MAX;
/// `f(x)`, `\mathrm{Hold}[x]`.
const CALL: u16 = 7000;
const POWER: u16 = 5900;
/// `\frac{a}{b}`: a factor without parentheses, a base with them.
const FRAC: u16 = 4700;
/// `1.5\times 10^{20}` and `{}^{\circ}`: likewise.
const SCIENTIFIC: u16 = 4500;
const TIMES: u16 = 4000;
/// `-x` and negative numbers: unlike `InputForm`, Mathematica writes a
/// negative factor in parentheses, `a (-b)`.
const MINUS: u16 = 3500;
const PLUS: u16 = 3100;

// --- Notations ----------------------------------------------------------------

/// Symbols written as a notation of their own rather than by name. Phase 2
/// lets the crate that defines a symbol register its notation; until then
/// these are the ones `rtm-core` defines (or reads, as `°`).
const SYMBOLS: [(&str, &str); 5] = [
    ("System`Degree", "{}^{\\circ}"),
    ("System`E", "e"),
    ("System`I", "i"),
    ("System`Infinity", "\\infty"),
    ("System`Pi", "\\pi"),
];

/// Names written as a Greek letter, as Mathematica writes them: lowercase
/// only (`Omega` stays a name).
const GREEK_NAMES: [&str; 24] = [
    "alpha", "beta", "chi", "delta", "epsilon", "eta", "gamma", "iota", "kappa", "lambda", "mu",
    "nu", "omega", "omicron", "phi", "pi", "psi", "rho", "sigma", "tau", "theta", "upsilon", "xi",
    "zeta",
];

/// The TeX for a Greek or other letter-like character, as Mathematica
/// writes it: `\alpha`, `\varepsilon` for `ε` (`\[CurlyEpsilon]`), `A` for
/// a capital alpha. Characters with no LaTeX command (koppa, sampi) are
/// left out: they are written as themselves.
fn letter_command(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "\\alpha",
        'β' => "\\beta",
        'γ' => "\\gamma",
        'δ' => "\\delta",
        'ϵ' => "\\epsilon",
        'ε' => "\\varepsilon",
        'ζ' => "\\zeta",
        'η' => "\\eta",
        'θ' => "\\theta",
        'ϑ' => "\\vartheta",
        'ι' => "\\iota",
        'κ' => "\\kappa",
        'ϰ' => "\\varkappa",
        'λ' => "\\lambda",
        'μ' | 'µ' => "\\mu",
        'ν' => "\\nu",
        'ξ' => "\\xi",
        'ο' => "o",
        'π' => "\\pi",
        'ϖ' => "\\varpi",
        'ρ' => "\\rho",
        'ϱ' => "\\varrho",
        'σ' => "\\sigma",
        'ς' | 'Ϛ' | 'ϛ' => "\\varsigma",
        'τ' => "\\tau",
        'υ' => "\\upsilon",
        'ϕ' => "\\phi",
        'φ' => "\\varphi",
        'χ' => "\\chi",
        'ψ' => "\\psi",
        'ω' => "\\omega",
        'ϝ' => "\\digamma",
        'Α' => "A",
        'Β' => "B",
        'Γ' => "\\Gamma",
        'Δ' => "\\Delta",
        'Ε' => "E",
        'Ζ' => "Z",
        'Η' => "H",
        'Θ' => "\\Theta",
        'Ι' => "I",
        'Κ' => "K",
        'Λ' => "\\Lambda",
        'Μ' => "M",
        'Ν' => "N",
        'Ξ' => "\\Xi",
        'Ο' => "O",
        'Π' => "\\Pi",
        'Ρ' => "P",
        'Σ' => "\\Sigma",
        'Τ' => "T",
        'Υ' => "\\Upsilon",
        'ϒ' => "\\varUpsilon",
        'Φ' => "\\Phi",
        'Χ' => "X",
        'Ψ' => "\\Psi",
        'Ω' => "\\Omega",
        'Ϝ' => "F",
        'ℓ' => "\\ell",
        'ℏ' => "\\hbar",
        'ð' => "\\eth",
        _ => return None,
    })
}

// --- Writing ------------------------------------------------------------------

/// A bracket that becomes `\left(`…`\right)` around something tall.
#[derive(Debug, Clone, Copy)]
enum Bracket {
    /// `(` `)`.
    Paren,
    /// `\{` `\}`: lists.
    Brace,
    /// `[` `]`: arguments of ``System` `` functions without a notation.
    Square,
}

impl Bracket {
    fn open(self) -> &'static str {
        match self {
            Bracket::Paren => "(",
            Bracket::Brace => "\\{",
            Bracket::Square => "[",
        }
    }

    fn close(self) -> &'static str {
        match self {
            Bracket::Paren => ")",
            Bracket::Brace => "\\}",
            Bracket::Square => "]",
        }
    }
}

/// The text being written: spaces where TeX needs them, and `\left` and
/// `\right` for brackets around something tall (a fraction, a root, a
/// superscript), as Mathematica uses them.
#[derive(Debug, Default)]
struct Writer {
    out: String,
    /// Open brackets: where each starts, and whether it holds something
    /// tall yet.
    open: Vec<(usize, bool)>,
    /// Where `\left` goes, for brackets closed as `\right`.
    lefts: Vec<usize>,
    /// A space between factors is due before the next text.
    space: bool,
}

impl Writer {
    fn text(&mut self, s: &str) {
        let Some(first) = s.chars().next() else {
            return;
        };
        if core::mem::take(&mut self.space) {
            // `2\ 3`: digits next to digits would read as one number.
            let digit = |c: char| c.is_ascii_digit() || c == '.';
            self.out
                .push_str(if self.out.ends_with(digit) && digit(first) {
                    "\\ "
                } else {
                    " "
                });
        } else if first.is_ascii_alphabetic() && ends_with_control_word(&self.out) {
            // `\pi r`: `\pir` would be another command.
            self.out.push(' ');
        }
        self.out.push_str(s);
    }

    fn space(&mut self) {
        self.space = true;
    }

    fn open(&mut self, bracket: Bracket) {
        self.text(bracket.open());
        let at = self.out.len() - bracket.open().len();
        self.open.push((at, false));
    }

    fn close(&mut self, bracket: Bracket) {
        let Some((at, tall)) = self.open.pop() else {
            unreachable!("brackets come in pairs");
        };
        if tall {
            self.lefts.push(at);
            self.text("\\right");
            self.out.push_str(bracket.close());
            self.tall();
        } else {
            self.text(bracket.close());
        }
    }

    /// Something tall was written: the brackets around it grow.
    fn tall(&mut self) {
        if let Some((_, tall)) = self.open.last_mut() {
            *tall = true;
        }
    }

    fn finish(mut self) -> String {
        if self.lefts.is_empty() {
            return self.out;
        }
        self.lefts.sort_unstable();
        let mut text = String::with_capacity(self.out.len() + 5 * self.lefts.len());
        let mut from = 0;
        for &at in &self.lefts {
            text.push_str(&self.out[from..at]);
            text.push_str("\\left");
            from = at;
        }
        text.push_str(&self.out[from..]);
        text
    }
}

/// Whether `s` ends with a command made of letters, such as `\pi`, which a
/// letter after it would lengthen.
fn ends_with_control_word(s: &str) -> bool {
    let word = s.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let backslashes = word.bytes().rev().take_while(|&b| b == b'\\').count();
    word.len() < s.len() && backslashes % 2 == 1
}

// --- Layout -------------------------------------------------------------------

/// Part of the text.
#[derive(Debug)]
enum Piece {
    /// An expression, in parentheses if it binds less tightly than the
    /// given precedence.
    Expr(Expr, u16),
    Str(&'static str),
    Text(String),
    Open(Bracket),
    Close(Bracket),
    /// What follows is tall: brackets around it become `\left` `\right`.
    Tall,
    /// The space between two factors.
    Space,
}

/// An expression's text one level deep.
#[derive(Debug)]
struct Layout {
    prec: u16,
    pieces: Vec<Piece>,
}

impl Layout {
    fn atom(text: String) -> Layout {
        Layout {
            prec: ATOM,
            pieces: vec![Piece::Text(text)],
        }
    }
}

fn layout(expr: &Expr, names: &mut ShortNames<'_>) -> Layout {
    match expr.kind() {
        ExprKind::Symbol(id) => {
            let text = symbol(id, names);
            // `{}^{\circ}` is a superscript: a base needs parentheses.
            if text.starts_with("{}^") {
                Layout {
                    prec: SCIENTIFIC,
                    pieces: vec![Piece::Tall, Piece::Text(text)],
                }
            } else {
                Layout::atom(text)
            }
        }
        ExprKind::String(s) => Layout::atom(string(s)),
        ExprKind::Number(n) => number(n),
        ExprKind::Normal { head, args } => head
            .as_symbol()
            .and_then(|id| notation(id, args, names))
            .unwrap_or_else(|| call(head, args)),
    }
}

/// The notation of `head[args]`, if it has one for these arguments.
fn notation(head: SymbolId, args: &[Expr], names: &mut ShortNames<'_>) -> Option<Layout> {
    match head {
        system::Plus => plus(args),
        system::Times => times(args),
        system::Power => power(args, names),
        system::Sqrt => match args {
            [x] => Some(Layout {
                prec: ATOM,
                pieces: root(x, &Integer::from(2)),
            }),
            _ => None,
        },
        system::List => Some(list(args)),
        _ => None,
    }
}

/// `f(x, y)`, and `\mathrm{Hold}[x]` for ``System` `` functions without a
/// notation, as Mathematica writes them.
fn call(head: &Expr, args: &[Expr]) -> Layout {
    let bracket = match head.as_symbol() {
        Some(id) if id.name().context() == "System`" => Bracket::Square,
        _ => Bracket::Paren,
    };
    let mut pieces = vec![Piece::Expr(head.clone(), CALL), Piece::Open(bracket)];
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Str(","));
        }
        pieces.push(Piece::Expr(arg.clone(), 0));
    }
    pieces.push(Piece::Close(bracket));
    Layout { prec: CALL, pieces }
}

/// `\{a,b\}`, or a matrix for a list of lists of the same length.
fn list(args: &[Expr]) -> Layout {
    let columns = args.first().map_or(0, |row| row.args().len());
    let matrix = columns > 0
        && args
            .iter()
            .all(|row| row.has_head(system::List) && row.args().len() == columns);
    let mut pieces = Vec::new();
    if matrix {
        pieces.push(Piece::Tall);
        pieces.push(Piece::Text(format!(
            "\\left(\\begin{{array}}{{{}}} ",
            "c".repeat(columns)
        )));
        for (i, row) in args.iter().enumerate() {
            if i > 0 {
                pieces.push(Piece::Str(" \\\\ "));
            }
            for (j, entry) in row.args().iter().enumerate() {
                if j > 0 {
                    pieces.push(Piece::Str(" & "));
                }
                pieces.push(Piece::Expr(entry.clone(), 0));
            }
        }
        pieces.push(Piece::Str(" \\end{array}\\right)"));
    } else {
        pieces.push(Piece::Open(Bracket::Brace));
        for (i, arg) in args.iter().enumerate() {
            if i > 0 {
                pieces.push(Piece::Str(","));
            }
            pieces.push(Piece::Expr(arg.clone(), 0));
        }
        pieces.push(Piece::Close(Bracket::Brace));
    }
    Layout { prec: ATOM, pieces }
}

// --- Names, strings and numbers -------------------------------------------------

/// A symbol: its notation, or its name. One-letter names are italic as
/// they are, longer ones `\mathit{xy}`, ``System` `` ones upright
/// (`\mathrm{True}`); lowercase Greek names are the letter (`\mu`). A name
/// that does not print short is written in full, with grave accents for
/// the context marks.
fn symbol(id: SymbolId, names: &mut ShortNames<'_>) -> String {
    let name = id.name();
    if let Some((_, tex)) = SYMBOLS.iter().find(|(full, _)| *full == name.as_str()) {
        return (*tex).to_owned();
    }
    let upright = name.context() == "System`";
    let short = names.prints_short(id);
    let text = if short { name.short() } else { name.as_str() };
    if short && !upright {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if let Some(command) = letter_command(c) {
                return command.to_owned();
            }
            return text.to_owned();
        }
        if GREEK_NAMES.contains(&text) {
            return if text == "omicron" {
                "o".to_owned()
            } else {
                format!("\\{text}")
            };
        }
    }
    let mut out = String::from(if upright { "\\mathrm{" } else { "\\mathit{" });
    for c in text.chars() {
        if ends_with_control_word(&out) && c.is_ascii_alphabetic() {
            out.push(' ');
        }
        match c {
            '$' => out.push_str("\\$"),
            '`' => out.push_str("\\grave{}"),
            c => match letter_command(c) {
                Some(command) => out.push_str(command),
                None => out.push(c),
            },
        }
    }
    out.push('}');
    out
}

/// A string: `\text{...}`. Characters special to TeX are escaped; those
/// with no text form are written in math, as Mathematica does
/// (`$\sim$` for `~`, `$\backslash$`), and so are Greek letters.
fn string(s: &str) -> String {
    let mut out = String::from("\\text{");
    let mut math = false;
    let mut put = |out: &mut String, in_math: bool, text: &str| {
        if in_math != math {
            out.push('$');
            math = in_math;
        } else if in_math && ends_with_control_word(out) && text.starts_with(char::is_alphabetic) {
            out.push(' ');
        }
        out.push_str(text);
    };
    for c in s.chars() {
        match c {
            '_' | '$' | '%' | '#' | '&' | '{' | '}' => {
                let mut escaped = String::from('\\');
                escaped.push(c);
                put(&mut out, false, &escaped);
            }
            '"' => put(&mut out, false, "\\texttt{\"}"),
            '~' => put(&mut out, true, "\\sim"),
            '^' => put(&mut out, true, "{}^{\\wedge}"),
            '\\' => put(&mut out, true, "\\backslash"),
            // As the string's escape reads: `\n`, `\001`.
            c if c.is_control() => {
                put(&mut out, true, "\\backslash");
                let escape = match c {
                    '\n' => "n".to_owned(),
                    '\t' => "t".to_owned(),
                    '\r' => "r".to_owned(),
                    '\u{8}' => "b".to_owned(),
                    '\u{C}' => "f".to_owned(),
                    c => format!("{:03o}", u32::from(c)),
                };
                put(&mut out, false, &escape);
            }
            c => match letter_command(c) {
                Some(command) if command.starts_with('\\') => put(&mut out, true, command),
                Some(letter) => put(&mut out, false, letter),
                None => put(&mut out, false, c.encode_utf8(&mut [0; 4])),
            },
        }
    }
    if math {
        out.push('$');
    }
    out.push('}');
    out
}

/// `7`, `-7`, `\frac{1}{3}`, `1.5`, `1.5\times 10^{20}`.
fn number(n: &Number) -> Layout {
    if let Some(q) = n.as_rational() {
        let negative = q.numer().is_negative();
        let mut pieces = vec![Piece::Tall];
        if negative {
            pieces.push(Piece::Str("-"));
        }
        pieces.push(Piece::Text(format!(
            "\\frac{{{}}}{{{}}}",
            q.numer().abs(),
            q.denom()
        )));
        return Layout {
            prec: if negative { MINUS } else { FRAC },
            pieces,
        };
    }
    if let Some(x) = n.as_real() {
        return real(x);
    }
    Layout {
        prec: if n.is_negative() { MINUS } else { ATOM },
        pieces: vec![Piece::Text(n.to_string())],
    }
}

/// A real with all its digits, an arbitrary-precision one padded with
/// zeros to its precision as Mathematica pads it (``1.5`5`` is
/// `1.5000`), and its exponent as a power of ten.
fn real(x: &Real) -> Layout {
    let text = x.to_string();
    let (mantissa, exponent) = match text.split_once("*^") {
        Some((m, e)) => (m, Some(e)),
        None => (text.as_str(), None),
    };
    // Drop the precision mark: ``1.5`30.``.
    let mut mantissa = mantissa.split('`').next().unwrap_or(mantissa).to_owned();
    if !x.is_machine() {
        let significant = mantissa
            .bytes()
            .filter(u8::is_ascii_digit)
            .skip_while(|&b| b == b'0')
            .count();
        // Precision in digits, as Mathematica counts them: 19.09 shows 19.
        let wanted = (x.precision().digits() + 1e-9).floor();
        if significant > 0 && wanted.is_finite() && (significant as f64) < wanted {
            for _ in significant..wanted as usize {
                mantissa.push('0');
            }
        }
    }
    let negative = mantissa.starts_with('-');
    let mut pieces = vec![Piece::Text(mantissa)];
    let mut prec = if negative { MINUS } else { ATOM };
    if let Some(e) = exponent {
        pieces.push(Piece::Tall);
        pieces.push(Piece::Text(format!("\\times 10^{}", braced(e))));
        prec = prec.min(SCIENTIFIC);
    }
    Layout { prec, pieces }
}

/// A superscript's text: `2`, or `{20}` and `{-6}` in braces.
fn braced(text: &str) -> String {
    if text.len() == 1 {
        text.to_owned()
    } else {
        format!("{{{text}}}")
    }
}

// --- Sums, products and powers -------------------------------------------------

/// `a+b-c`: a term after the first with a negative coefficient is written
/// after `-`, negated.
fn plus(args: &[Expr]) -> Option<Layout> {
    let terms = flatten(system::Plus, args);
    let (first, rest) = terms.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let mut pieces = vec![Piece::Expr(first.clone(), PLUS + 1)];
    for term in rest {
        match negated_term(term) {
            Some(negated) => {
                pieces.push(Piece::Str("-"));
                pieces.push(Piece::Expr(negated, PLUS + 1));
            }
            None => {
                pieces.push(Piece::Str("+"));
                pieces.push(Piece::Expr(term.clone(), PLUS + 1));
            }
        }
    }
    Some(Layout { prec: PLUS, pieces })
}

/// The negation of a term written after `-`: a negative number, or a
/// product whose first factor is one.
fn negated_term(term: &Expr) -> Option<Expr> {
    if let Some(n) = term.as_number() {
        return n.is_negative().then(|| Expr::number(-n));
    }
    if !term.has_head(system::Times) {
        return None;
    }
    negate_product(&flatten(system::Times, term.args()))
}

/// A product: `-a b`, `2 x`, or a fraction when some factors are
/// denominators.
fn times(args: &[Expr]) -> Option<Layout> {
    let factors = product_factors(args);
    if factors.len() < 2 {
        return None;
    }
    if let Some(n) = factors[0].as_number().filter(|n| n.is_negative()) {
        // `-2 a`, `-\frac{2 a}{3}`: the sign goes in front.
        let n = -n;
        let rest = &factors[1..];
        let product = if n.as_integer().is_some_and(Integer::is_one) {
            match rest {
                [single] => single.clone(),
                _ => Expr::normal(system::Times, rest.iter().cloned()),
            }
        } else {
            Expr::normal(
                system::Times,
                core::iter::once(Expr::number(n)).chain(rest.iter().cloned()),
            )
        };
        return Some(Layout {
            prec: MINUS,
            pieces: vec![Piece::Str("-"), Piece::Expr(product, MINUS + 1)],
        });
    }
    let (num, den) = split_fraction(&factors);
    if den.is_empty() {
        let mut pieces = Vec::with_capacity(2 * num.len());
        factors_of(&mut pieces, &num);
        return Some(Layout {
            prec: TIMES,
            pieces,
        });
    }
    Some(fraction(&num, &den))
}

/// The factors of a product, with nested products spliced in (deviation
/// 13), except negative ones after the first factor: `Times[3, Times[-1,
/// x]]` is `3 (-x)`, as Mathematica writes it, not `3 (-1) x`.
fn product_factors(args: &[Expr]) -> Vec<Expr> {
    let mut out = Vec::with_capacity(args.len());
    let mut todo: Vec<&Expr> = args.iter().rev().collect();
    while let Some(e) = todo.pop() {
        let negative = || {
            e.args()
                .first()
                .and_then(Expr::as_number)
                .is_some_and(Number::is_negative)
        };
        if e.has_head(system::Times) && e.args().len() >= 2 && (out.is_empty() || !negative()) {
            todo.extend(e.args().iter().rev());
        } else {
            out.push(e.clone());
        }
    }
    out
}

/// The factors of a product split into numerator and denominator: a
/// rational's numerator and denominator, and the powers with a
/// negative integer or real exponent, as Mathematica splits them. `x^{-a}`
/// and `x^{-2/3}` stay superscripts.
fn split_fraction(factors: &[Expr]) -> (Vec<Expr>, Vec<Expr>) {
    let mut num = Vec::new();
    let mut den = Vec::new();
    for f in factors {
        if let Some(q) = f.as_number().and_then(Number::as_rational) {
            num.push(Expr::number(q.numer().clone()));
            den.push(Expr::number(q.denom().clone()));
        } else if let Some(d) = denominator(f) {
            den.push(d);
        } else {
            num.push(f.clone());
        }
    }
    // No numerator 1 beside other factors: `\frac{a}{2}` for `a/2` and for
    // `a*(1/2)`, which reads as `Times[a, Times[1, Power[2, -1]]]`.
    if !den.is_empty() {
        num.retain(|f| {
            f.as_number()
                .and_then(Number::as_integer)
                .is_none_or(|n| !n.is_one())
        });
    }
    (num, den)
}

/// What `f` puts in a denominator: `x` for `x^-1`, `x^2` for `x^-2`,
/// `x^{1.5}` for `x^-1.5`.
fn denominator(f: &Expr) -> Option<Expr> {
    if !f.has_head(system::Power) {
        return None;
    }
    let [base, exponent] = f.args() else {
        return None;
    };
    let n = exponent
        .as_number()
        .filter(|n| n.is_negative() && n.as_rational().is_none())?;
    Some(if n == &Number::MINUS_ONE {
        base.clone()
    } else {
        Expr::normal(system::Power, [base.clone(), Expr::number(-n)])
    })
}

/// `\frac{num}{den}`, with `1` for an empty numerator. A sign in the
/// denominator goes in front, as Mathematica puts it: `a/-b` is
/// `-\frac{a}{b}`.
fn fraction(num: &[Expr], den: &[Expr]) -> Layout {
    let mut negative = false;
    let den: Vec<Expr> = den
        .iter()
        .map(|d| match negated_term(d) {
            Some(negated) => {
                negative = !negative;
                negated
            }
            None => d.clone(),
        })
        .collect();
    let mut pieces = vec![Piece::Tall];
    if negative {
        pieces.push(Piece::Str("-"));
    }
    pieces.push(Piece::Str("\\frac{"));
    fraction_part(&mut pieces, num);
    pieces.push(Piece::Str("}{"));
    fraction_part(&mut pieces, &den);
    pieces.push(Piece::Str("}"));
    Layout {
        prec: if negative { MINUS } else { FRAC },
        pieces,
    }
}

fn fraction_part(pieces: &mut Vec<Piece>, factors: &[Expr]) {
    match factors {
        [] => pieces.push(Piece::Str("1")),
        // A single numerator or denominator needs no parentheses:
        // `\frac{a+b}{c}`.
        [single] => pieces.push(Piece::Expr(single.clone(), 0)),
        _ => factors_of(pieces, factors),
    }
}

/// Factors with spaces between them, each in parentheses unless it binds
/// more tightly than a product.
fn factors_of(pieces: &mut Vec<Piece>, factors: &[Expr]) {
    for (i, f) in factors.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Space);
        }
        pieces.push(Piece::Expr(f.clone(), TIMES + 1));
    }
}

/// `x^2`, `x^{a+b}`, `\sqrt{x}`, `\sqrt[3]{x}`, `\frac{1}{x^2}`.
fn power(args: &[Expr], names: &mut ShortNames<'_>) -> Option<Layout> {
    let [base, exponent] = args else {
        return None;
    };
    if let Some((n, d)) = exact_fraction(exponent)
        && !d.is_one()
    {
        if n.is_one() {
            return Some(Layout {
                prec: ATOM,
                pieces: root(base, &d),
            });
        }
        if n == Integer::MINUS_ONE {
            let mut pieces = vec![Piece::Tall, Piece::Str("\\frac{1}{")];
            pieces.extend(root(base, &d));
            pieces.push(Piece::Str("}"));
            return Some(Layout { prec: FRAC, pieces });
        }
    }
    let whole = Expr::normal(system::Power, [base.clone(), exponent.clone()]);
    if let Some(d) = denominator(&whole) {
        return Some(fraction(&[], &[d]));
    }
    let mut pieces = vec![Piece::Expr(base.clone(), POWER + 1), Piece::Tall];
    if let Some(text) = single_character(exponent, names) {
        pieces.push(Piece::Str("^"));
        pieces.push(Piece::Text(text));
    } else {
        pieces.push(Piece::Str("^{"));
        match inline_fraction(exponent) {
            Some(inline) => pieces.extend(inline),
            None => pieces.push(Piece::Expr(exponent.clone(), 0)),
        }
        pieces.push(Piece::Str("}"));
    }
    Some(Layout {
        prec: POWER,
        pieces,
    })
}

/// `\sqrt{x}` or `\sqrt[n]{x}`.
fn root(base: &Expr, n: &Integer) -> Vec<Piece> {
    vec![
        Piece::Tall,
        if n.to_i64() == Some(2) {
            Piece::Str("\\sqrt{")
        } else {
            Piece::Text(format!("\\sqrt[{n}]{{"))
        },
        Piece::Expr(base.clone(), 0),
        Piece::Str("}"),
    ]
}

/// The text of an exponent that needs no braces: one letter or digit.
fn single_character(e: &Expr, names: &mut ShortNames<'_>) -> Option<String> {
    let text = match e.kind() {
        ExprKind::Symbol(id) => symbol(id, names),
        ExprKind::Number(n) if n.as_integer().is_some() => n.to_string(),
        _ => return None,
    };
    (text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric()).then_some(text)
}

/// An exponent written `a/b` rather than as `\frac`, as Mathematica writes
/// it: a quotient of two single symbols or numbers (`x^{2/3}`, `x^{a/b}`,
/// `x^{-1/n}`, `x^{\pi/2}`).
fn inline_fraction(e: &Expr) -> Option<Vec<Piece>> {
    if let Some(q) = e.as_number().and_then(Number::as_rational) {
        return Some(vec![Piece::Text(format!("{}/{}", q.numer(), q.denom()))]);
    }
    let factors = if e.has_head(system::Times) {
        product_factors(e.args())
    } else if e.has_head(system::Power) {
        vec![e.clone()]
    } else {
        return None;
    };
    let (num, den) = split_fraction(&factors);
    let [den] = den.as_slice() else {
        return None;
    };
    let simple = |e: &Expr| match e.kind() {
        ExprKind::Symbol(_) => true,
        ExprKind::Number(n) => !n.is_negative() && n.as_rational().is_none(),
        _ => false,
    };
    let numerator = match num.as_slice() {
        [] => Piece::Str("1"),
        // `-1/n`: a negative number is the whole numerator.
        [n] if simple(n) || n.as_number().is_some_and(|n| n.as_rational().is_none()) => {
            Piece::Expr(n.clone(), 0)
        }
        _ => return None,
    };
    if !simple(den) {
        return None;
    }
    Some(vec![
        numerator,
        Piece::Str("/"),
        Piece::Expr(den.clone(), 0),
    ])
}

/// `e` as an exact fraction `n/d` (`d` positive), when it is one written
/// out: `1/3` reads as `Times[1, Power[3, -1]]`, which Mathematica writes
/// as the rational it stands for (`x^(1/3)` is `\sqrt[3]{x}`).
fn exact_fraction(e: &Expr) -> Option<(Integer, Integer)> {
    let value = exact_value(e)?;
    if let Some(n) = value.as_integer() {
        return Some((n.clone(), Integer::ONE));
    }
    let q = value.as_rational()?;
    Some((q.numer().clone(), q.denom().clone()))
}

fn exact_value(e: &Expr) -> Option<Number> {
    if let Some(n) = e.as_number() {
        return n.is_exact().then(|| n.clone());
    }
    if e.has_head(system::Power) {
        let [base, exponent] = e.args() else {
            return None;
        };
        let k = base.as_number().filter(|k| k.as_integer().is_some())?;
        return (exponent.as_number() == Some(&Number::MINUS_ONE))
            .then(|| k.recip().ok())
            .flatten();
    }
    if e.has_head(system::Times) && e.args().len() >= 2 {
        let mut product = Number::ONE;
        for f in e.args() {
            product = product.checked_mul(&exact_value(f)?).ok()?;
        }
        return Some(product);
    }
    None
}
