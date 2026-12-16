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
//! - Function notations (`\sin(x)`, `J_n(x)`, `\frac{\partial f}{\partial
//!   x}`) come from the crates that define the functions; so far only
//!   arithmetic, `Sqrt`, lists, the constants and the operators have theirs.
//! - Operators take Mathematica's signs and parentheses (`a\to b`,
//!   `\text{x$\_$}`, `(a=b)=c`), with `x\mapsto x^2` and
//!   `a\leftrightarrow b` where Mathematica writes `\unicode{...}`, which
//!   only MathJax reads, and parentheses where its text is unclear:
//!   `(a\&) b`, `-\frac{a}{3}` for `a (-1/3)`.

use core::fmt;

use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_num::{Integer, Number, Real};

use super::ShortNames;
use super::input_form::{flatten, looks_negative, negated_product, user_ordered};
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
const MESSAGE: u16 = 7500;
/// `<<\text{file}`.
const GET: u16 = 7200;
/// `f(x)`, `\mathrm{Hold}[x]`, `a[[1]]`.
const CALL: u16 = 7000;
const PATTERN_TEST: u16 = 6800;
const INCREMENT: u16 = 6600;
const COMPOSITION: u16 = 6500;
const RIGHT_COMPOSITION: u16 = 6480;
const MAP: u16 = 6200;
const STRING_JOIN: u16 = 6000;
/// Also `f'`: superscripts.
const POWER: u16 = 5900;
/// `a!`: below `^`, as Mathematica writes `x^2!` and `(a!)^2`.
const FACTORIAL: u16 = 5850;
const NON_COMMUTATIVE: u16 = 5100;
const DOT: u16 = 4900;
/// `\frac{a}{b}`: a factor without parentheses, a base with them.
const FRAC: u16 = 4700;
/// `1.5\times 10^{20}` and `{}^{\circ}`: likewise.
const SCIENTIFIC: u16 = 4500;
const TIMES: u16 = 4000;
/// `-x` and negative numbers: unlike `InputForm`, Mathematica writes a
/// negative factor in parentheses, `a (-b)`.
const MINUS: u16 = 3500;
const PLUS: u16 = 3100;
const SPAN: u16 = 3050;
const COMPARE: u16 = 2900;
const ELEMENT: u16 = 2500;
const NOT: u16 = 2300;
/// `\land` and `\lor`, as if they bound equally tightly: `a\lor (b\land c)`.
const AND_OR: u16 = 2150;
const REPEATED: u16 = 1700;
const ALTERNATIVES: u16 = 1600;
const PATTERN: u16 = 1500;
const OPTIONAL: u16 = 1400;
const STRING_EXPRESSION: u16 = 1350;
const CONDITION: u16 = 1300;
const TWO_WAY_RULE: u16 = 1250;
const RULE: u16 = 1200;
const REPLACE: u16 = 1100;
const ASSIGN_OP: u16 = 1000;
const FUNCTION: u16 = 900;
const SET: u16 = 400;
const PUT: u16 = 300;
const COMPOUND: u16 = 100;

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
    /// `\langle|` `|\rangle`: associations (a deviation: Mathematica writes
    /// private-use characters).
    Association,
}

impl Bracket {
    /// The opening text; `\left` goes before all of it.
    fn open(self) -> &'static str {
        match self {
            Bracket::Paren => "(",
            Bracket::Brace => "\\{",
            Bracket::Square => "[",
            Bracket::Association => "\\langle|",
        }
    }

    /// The closing text: the part that keeps its size, then the delimiter
    /// that `\right` goes before (`|\right\rangle`).
    fn close(self) -> (&'static str, &'static str) {
        match self {
            Bracket::Paren => ("", ")"),
            Bracket::Brace => ("", "\\}"),
            Bracket::Square => ("", "]"),
            Bracket::Association => ("|", "\\rangle"),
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
        let (fixed, delimiter) = bracket.close();
        self.text(fixed);
        if tall {
            self.lefts.push(at);
            self.text("\\right");
            self.out.push_str(delimiter);
            self.tall();
        } else {
            self.text(delimiter);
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
        ExprKind::Number(n) if n.is_complex() => layout(&complex_expr(n), names),
        ExprKind::Number(n) => number(n),
        ExprKind::Association(a) => association(a.rules()),
        ExprKind::Normal { head, args } => match head.as_symbol() {
            Some(id) => notation(id, args, names),
            None => derivative(head, args),
        }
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
        system::DirectedInfinity => infinity(args, names),
        system::Part => part(args),
        system::CompoundExpression => compound(args),
        system::Span if (2..=3).contains(&args.len()) => Some(run(args, "\\text{;;}", SPAN)),
        system::MessageName => message_name(args),
        system::Blank | system::BlankSequence | system::BlankNullSequence => {
            blank_text(None, head, args, false, names).map(Layout::atom)
        }
        system::Pattern => pattern(args, names),
        system::Optional => optional(args, names),
        system::PatternTest => match args {
            [p, test] => Some(Layout {
                prec: PATTERN_TEST,
                pieces: vec![
                    Piece::Expr(p.clone(), PATTERN_TEST + 1),
                    Piece::Str("?"),
                    Piece::Expr(test.clone(), ATOM),
                ],
            }),
            _ => None,
        },
        system::Slot | system::SlotSequence => slot(head, args),
        system::Out => out(args),
        system::TagSet | system::TagSetDelayed | system::TagUnset => tag_set(head, args),
        system::Inequality => inequality(args),
        system::Function => function(args),
        system::Get => match args {
            [file] => Some(Layout {
                prec: GET,
                pieces: vec![Piece::Str("<<"), Piece::Text(string(file.as_str()?))],
            }),
            _ => None,
        },
        system::Put | system::PutAppend => match args {
            [e, file] => Some(Layout {
                prec: PUT,
                pieces: vec![
                    Piece::Expr(e.clone(), PUT + 1),
                    Piece::Str(if head == system::Put { ">>" } else { ">>>" }),
                    Piece::Text(string(file.as_str()?)),
                ],
            }),
            _ => None,
        },
        _ => styled(head, args),
    }
}

/// `\infty` for `DirectedInfinity[d]` with a positive real `d`, `-\infty`
/// for a negative one, else `d \infty` with `d` a factor that does not
/// start with a sign (`i \infty`, `(-i) \infty`, `x \infty`), and
/// `\text{ComplexInfinity}` for `DirectedInfinity[]`, as Mathematica
/// writes them. A sum keeps `+` before `-\infty` (`a+-\infty`), since the
/// term is not a product with a negative coefficient.
fn infinity(args: &[Expr], names: &mut ShortNames<'_>) -> Option<Layout> {
    let infinity = Expr::symbol(system::Infinity);
    match args {
        [] => Some(Layout::atom("\\text{ComplexInfinity}".to_owned())),
        [d] => Some(match d.as_number() {
            Some(n) if !n.is_complex() && n.is_positive() => layout(&infinity, names),
            Some(n) if !n.is_complex() => {
                layout(&Expr::normal(system::Times, [d.clone(), infinity]), names)
            }
            _ => Layout {
                prec: TIMES,
                pieces: vec![
                    Piece::Expr(d.clone(), TIMES),
                    Piece::Space,
                    Piece::Text("\\infty".to_owned()),
                ],
            },
        }),
        _ => None,
    }
}

/// `f(x, y)`, and `\mathrm{Hold}[x]` for ``System` `` functions without a
/// notation, as Mathematica writes them.
fn call(head: &Expr, args: &[Expr]) -> Layout {
    let bracket = match head.as_symbol() {
        Some(id) if id.name().context() == "System`" => Bracket::Square,
        // As Mathematica writes it: `a[[1]][x]`.
        _ if head.has_head(system::Part) => Bracket::Square,
        _ => Bracket::Paren,
    };
    // A superscript needs no parentheses, as Mathematica writes `a^b(x)`
    // and `f'(x)`; other operators do: `(a b)(x)`, `(f\text{/@}x)(y)`.
    let superscript =
        head.has_head(system::Power) || head.head().is_some_and(|h| h.has_head(system::Derivative));
    let min = if superscript { POWER } else { PATTERN_TEST };
    let mut pieces = vec![Piece::Expr(head.clone(), min), Piece::Open(bracket)];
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
/// `\langle|a\to 1,b:\to 2|\rangle`: an association, written like a list
/// (a deviation: Mathematica writes private-use characters that no font
/// has). A normal expression `Association[a -> 1]` (held, never evaluated)
/// stays `\mathrm{Association}[a\to 1]`, as in Mathematica.
fn association(rules: &[Expr]) -> Layout {
    let mut pieces = vec![Piece::Open(Bracket::Association)];
    for (i, rule) in rules.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Str(","));
        }
        pieces.push(Piece::Expr(rule.clone(), 0));
    }
    pieces.push(Piece::Close(Bracket::Association));
    Layout { prec: ATOM, pieces }
}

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
    let mut text = Text::new();
    text.chars(s);
    text.finish()
}

/// Text in `\text{...}`, with the characters that need it in `$...$`.
struct Text {
    out: String,
    math: bool,
}

impl Text {
    fn new() -> Text {
        Text {
            out: String::from("\\text{"),
            math: false,
        }
    }

    /// Appends `s`, in math or not.
    fn put(&mut self, math: bool, s: &str) {
        if math != self.math {
            self.out.push('$');
            self.math = math;
        } else if math && ends_with_control_word(&self.out) && s.starts_with(char::is_alphabetic) {
            self.out.push(' ');
        }
        self.out.push_str(s);
    }

    /// Appends the characters of `s`, escaped.
    fn chars(&mut self, s: &str) {
        for c in s.chars() {
            match c {
                '_' | '$' | '%' | '#' | '&' | '{' | '}' => {
                    let escaped = format!("\\{c}");
                    self.put(false, &escaped);
                }
                '"' => self.put(false, "\\texttt{\"}"),
                '~' => self.put(true, "\\sim"),
                '^' => self.put(true, "{}^{\\wedge}"),
                '\\' => self.put(true, "\\backslash"),
                '`' => self.put(true, "\\grave{}"),
                // As the string's escape reads: `\n`, `\001`.
                c if c.is_control() => {
                    self.put(true, "\\backslash");
                    let escape = match c {
                        '\n' => "n".to_owned(),
                        '\t' => "t".to_owned(),
                        '\r' => "r".to_owned(),
                        '\u{8}' => "b".to_owned(),
                        '\u{C}' => "f".to_owned(),
                        c => format!("{:03o}", u32::from(c)),
                    };
                    self.put(false, &escape);
                }
                c => match letter_command(c) {
                    Some(command) if command.starts_with('\\') => self.put(true, command),
                    Some(letter) => self.put(false, letter),
                    None => self.put(false, c.encode_utf8(&mut [0; 4])),
                },
            }
        }
    }

    fn finish(mut self) -> String {
        if self.math {
            self.out.push('$');
        }
        self.out.push('}');
        self.out
    }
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

/// A complex number as the expression it is written as, `1+2 i` as
/// `Plus[1, Times[2, I]]` and `-i` as `Times[-1, I]`. An inexact real part
/// is kept when it is 0: `0.+2. i`, as Mathematica writes it.
fn complex_expr(n: &Number) -> Expr {
    let im = n.im();
    let i = Expr::symbol(system::I);
    let imaginary = if im.as_integer().is_some_and(Integer::is_one) {
        i
    } else {
        Expr::normal(system::Times, [Expr::number(im), i])
    };
    let re = n.re();
    if is_exact_zero(&re) {
        imaginary
    } else {
        Expr::normal(system::Plus, [Expr::number(re), imaginary])
    }
}

fn is_exact_zero(n: &Number) -> bool {
    n.is_zero() && n.is_exact()
}

/// Whether `n` is a complex number with an exact 0 as its real part: `2 i`,
/// `\frac{i}{2}`.
fn is_imaginary(n: &Number) -> bool {
    n.is_complex() && is_exact_zero(&n.re())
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
    if let [single] = args {
        // `+a`, as Mathematica writes `Plus[a]`.
        return Some(Layout {
            prec: MINUS,
            pieces: vec![Piece::Str("+"), Piece::Expr(single.clone(), MINUS + 1)],
        });
    }
    let terms = user_ordered(flatten(system::Plus, args));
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

/// The negation of a term written after `-`: a negative number or a
/// complex number that looks negative (`a-(1+2 i)`, `a-2 i`), or a product
/// whose first factor is one.
fn negated_term(term: &Expr) -> Option<Expr> {
    if let Some(n) = term.as_number() {
        return (n.is_negative() || looks_negative(n)).then(|| Expr::number(-n));
    }
    negated_product(term)
}

/// A product: `-a b`, `2 x`, or a fraction when some factors are
/// denominators.
fn times(args: &[Expr]) -> Option<Layout> {
    // Sorted before nested products are spliced in, so that a negative one
    // that comes first gives the sign in front.
    let factors = product_factors(&user_ordered(args.to_vec()));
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
/// x]]` is `3 (-x)`, as Mathematica writes it, not `3 (-1) x`. An
/// imaginary number is spliced in as the product it is written as, as
/// Mathematica does: `\frac{i x}{2}`, `-2 i x`, but `x (-2 i)`.
fn product_factors(args: &[Expr]) -> Vec<Expr> {
    let mut out = Vec::with_capacity(args.len());
    let mut todo: Vec<Expr> = args.iter().rev().cloned().collect();
    while let Some(e) = todo.pop() {
        let e = match e.as_number() {
            Some(n) if is_imaginary(n) => complex_expr(n),
            _ => e,
        };
        let negative = || {
            e.args()
                .first()
                .and_then(Expr::as_number)
                .is_some_and(Number::is_negative)
        };
        if e.has_head(system::Times) && e.args().len() >= 2 && (out.is_empty() || !negative()) {
            todo.extend(e.args().iter().rev().cloned());
        } else {
            out.push(e);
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
/// `x^{1.5}` for `x^-1.5`, `\sqrt{x}` for `x^{-1/2}`.
fn denominator(f: &Expr) -> Option<Expr> {
    if !f.has_head(system::Power) {
        return None;
    }
    let [base, exponent] = f.args() else {
        return None;
    };
    let n = exponent.as_number().filter(|n| n.is_negative())?;
    Some(if n == &Number::MINUS_ONE {
        base.clone()
    } else {
        Expr::normal(system::Power, [base.clone(), Expr::number(-n)])
    })
}

/// `\frac{num}{den}`, with `1` for an empty numerator. A sign in the
/// denominator goes in front, as Mathematica puts it: `a/-b` is
/// `-\frac{a}{b}`; so does the sign of a negative number in the
/// numerator: `-\frac{a}{3}` for `a (-1/3)`.
fn fraction(num: &[Expr], den: &[Expr]) -> Layout {
    let mut negative = false;
    let mut num: Vec<Expr> = num
        .iter()
        .map(|f| match f.as_number() {
            Some(n) if n.is_negative() => {
                negative = !negative;
                Expr::number(-n)
            }
            _ => f.clone(),
        })
        .collect();
    if num.len() > 1 {
        num.retain(|f| f.as_number().is_none_or(|n| n != &Number::ONE));
    }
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
    fraction_part(&mut pieces, &num);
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
        let min = if i == 0 {
            // A sign in front needs no parentheses: `+a b`.
            MINUS
        } else if prefixed(f) {
            // `a (\text{--}b)`, as `a (-b)`.
            ATOM
        } else {
            TIMES + 1
        };
        if i > 0 {
            pieces.push(Piece::Space);
        }
        pieces.push(Piece::Expr(f.clone(), min));
    }
}

/// Whether `e` is written with a prefix operator that binds tightly:
/// `\text{++}a`, `+a`.
fn prefixed(e: &Expr) -> bool {
    e.has_head(system::PreIncrement)
        || e.has_head(system::PreDecrement)
        || (e.has_head(system::Plus) && e.args().len() == 1)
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
        // `x^i`: `I` is written `i`, as the symbol is.
        ExprKind::Number(n) if n.is_exact() && *n == Number::i() => "i".into(),
        _ => return None,
    };
    (text.len() == 1 && text.as_bytes()[0].is_ascii_alphanumeric()).then_some(text)
}

/// An exponent written `a/b` rather than as `\frac`, as Mathematica writes
/// it: a quotient of two single symbols or numbers (`x^{2/3}`, `x^{a/b}`,
/// `x^{-1/n}`, `x^{\pi/2}`), and an imaginary number with a rational
/// imaginary part (`x^{i/2}`, `x^{3 i/2}`).
fn inline_fraction(e: &Expr) -> Option<Vec<Piece>> {
    if let Some(n) = e.as_number() {
        if let Some(q) = n.as_rational() {
            return Some(vec![Piece::Text(format!("{}/{}", q.numer(), q.denom()))]);
        }
        let im = n.im();
        let q = im.as_rational().filter(|_| is_imaginary(n))?;
        let coefficient = match q.numer().to_i64() {
            Some(1) => String::new(),
            Some(-1) => "-".into(),
            _ => format!("{} ", q.numer()),
        };
        return Some(vec![Piece::Text(format!("{coefficient}i/{}", q.denom()))]);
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
        ExprKind::Number(n) => !n.is_negative() && n.as_rational().is_none() && !n.is_complex(),
        _ => false,
    };
    let numerator = match num.as_slice() {
        [] => Piece::Str("1"),
        // `-1/n`: a negative number is the whole numerator.
        [n] if simple(n)
            || n.as_number()
                .is_some_and(|n| n.as_rational().is_none() && !n.is_complex()) =>
        {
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

// --- Operators ----------------------------------------------------------------

/// How a head with an ordinary operator form is written.
#[derive(Debug, Clone, Copy)]
enum Style {
    /// `a.b.c`, with nested runs flattened (deviation 13).
    Flat(&'static str, u16),
    /// `a=b=c`, `a|b|c`: a run of operands, kept nested.
    Run(&'static str, u16),
    /// `a\text{/.}\,b`, grouped to the left.
    Left(&'static str, u16),
    /// `a\to b`, grouped to the right.
    Right(&'static str, u16),
    /// `\neg a`.
    Prefix(&'static str, u16),
    /// `a!`.
    Postfix(&'static str, u16),
}

/// Heads with an ordinary operator form, written as Mathematica's `TeXForm`
/// writes them. Operators with no mathematical sign are written as their
/// text, `\text{/@}`.
const STYLES: &[(SymbolId, Style)] = {
    use Style::{Flat, Left, Postfix, Prefix, Right, Run};
    &[
        (system::Dot, Flat(".", DOT)),
        (
            system::NonCommutativeMultiply,
            Flat("\\text{**}", NON_COMMUTATIVE),
        ),
        (system::And, Flat("\\land", AND_OR)),
        (system::Or, Flat("\\lor", AND_OR)),
        (system::Composition, Flat("\\text{@*}", COMPOSITION)),
        (
            system::RightComposition,
            Flat("\\text{/*}", RIGHT_COMPOSITION),
        ),
        (
            system::StringExpression,
            Flat("\\sim\\sim", STRING_EXPRESSION),
        ),
        (system::StringJoin, Flat("<>", STRING_JOIN)),
        (system::Alternatives, Run("|", ALTERNATIVES)),
        (system::SameQ, Run("\\text{===}", COMPARE)),
        (system::UnsameQ, Run("\\text{=!=}", COMPARE)),
        (system::Equal, Run("=", COMPARE)),
        (system::Unequal, Run("\\neq", COMPARE)),
        (system::Less, Run("<", COMPARE)),
        (system::LessEqual, Run("\\leq", COMPARE)),
        (system::Greater, Run(">", COMPARE)),
        (system::GreaterEqual, Run("\\geq", COMPARE)),
        (system::Element, Run("\\in", ELEMENT)),
        (system::ReplaceAll, Left("\\text{/.}\\,", REPLACE)),
        (system::ReplaceRepeated, Left("\\text{//.}\\,", REPLACE)),
        (system::Condition, Left("\\text{/;}", CONDITION)),
        (system::Rule, Right("\\to", RULE)),
        (system::RuleDelayed, Right(":\\to", RULE)),
        // Mathematica: `\unicode{f120}`, which only MathJax reads.
        (system::TwoWayRule, Right("\\leftrightarrow", TWO_WAY_RULE)),
        (system::AddTo, Right("\\text{+=}", ASSIGN_OP)),
        (system::SubtractFrom, Right("\\text{-=}", ASSIGN_OP)),
        (system::TimesBy, Right("\\text{*=}", ASSIGN_OP)),
        (system::DivideBy, Right("\\text{/=}", ASSIGN_OP)),
        (system::ApplyTo, Right("\\text{//=}", ASSIGN_OP)),
        (system::Set, Right("=", SET)),
        (system::SetDelayed, Right("\\text{:=}", SET)),
        (system::UpSet, Right("\\text{${}^{\\wedge}$=}", SET)),
        (system::UpSetDelayed, Right("\\text{${}^{\\wedge}$:=}", SET)),
        (system::Map, Right("\\text{/@}", MAP)),
        (system::MapAll, Right("\\text{//@}", MAP)),
        (system::Apply, Right("\\text{@@}", MAP)),
        (system::MapApply, Right("\\text{@@@}", MAP)),
        (system::Not, Prefix("\\neg", NOT)),
        (system::PreIncrement, Prefix("\\text{++}", INCREMENT)),
        (system::PreDecrement, Prefix("\\text{--}", INCREMENT)),
        (system::Factorial, Postfix("!", FACTORIAL)),
        (system::Factorial2, Postfix("\\text{!!}", FACTORIAL)),
        (system::Increment, Postfix("\\text{++}", INCREMENT)),
        (system::Decrement, Postfix("\\text{--}", INCREMENT)),
        // Mathematica writes `a=.` as tightly as `a++`: `a\text{=.}+b`.
        (system::Unset, Postfix("\\text{=.}", INCREMENT)),
        (system::Repeated, Postfix("\\text{..}", REPEATED)),
        (system::RepeatedNull, Postfix("\\text{...}", REPEATED)),
    ]
};

/// The layout of a head in [`STYLES`].
fn styled(head: SymbolId, args: &[Expr]) -> Option<Layout> {
    let &(_, style) = STYLES.iter().find(|(h, _)| *h == head)?;
    let (op, prec, pieces) = match (style, args) {
        (Style::Flat(op, prec), _) => {
            let operands = flatten(head, args);
            if operands.len() < 2 {
                return None;
            }
            let mut layout = run(&operands, op, prec);
            if head == system::Dot && operands.iter().any(headless_blank) {
                // `(\_).b`, as Mathematica writes it, not `\_.b`, which
                // reads as an optional blank.
                layout.pieces = Vec::with_capacity(4 * operands.len());
                for (i, operand) in operands.iter().enumerate() {
                    if i > 0 {
                        layout.pieces.push(Piece::Str(op));
                    }
                    if headless_blank(operand) {
                        layout.pieces.extend(parenthesized(operand));
                    } else {
                        layout.pieces.push(Piece::Expr(operand.clone(), prec + 1));
                    }
                }
            }
            return Some(layout);
        }
        (Style::Run(op, prec), _) => {
            return (args.len() >= 2).then(|| run(args, op, prec));
        }
        (Style::Left(op, prec), [a, b]) => (
            op,
            prec,
            vec![
                Piece::Expr(a.clone(), prec),
                Piece::Expr(b.clone(), prec + 1),
            ],
        ),
        (Style::Right(op, prec), [a, b]) => (
            op,
            prec,
            vec![
                Piece::Expr(a.clone(), prec + 1),
                Piece::Expr(b.clone(), prec),
            ],
        ),
        (Style::Prefix(op, prec), [a]) => {
            return Some(Layout {
                prec,
                pieces: vec![Piece::Str(op), Piece::Expr(a.clone(), prec + 1)],
            });
        }
        (Style::Postfix(op, prec), [a]) => {
            let mut pieces = match head {
                // `a\text{++}\text{++}`, as Mathematica writes it; but
                // `(a!)!`, not `a!!`, and `(a\text{..})\text{..}`.
                system::Increment | system::Decrement => vec![Piece::Expr(a.clone(), prec)],
                // `(1)\text{..}` and `(\_)\text{..}`, as Mathematica writes
                // them: no dot beside a dot.
                system::Repeated | system::RepeatedNull
                    if a.as_number().is_some() || headless_blank(a) =>
                {
                    parenthesized(a)
                }
                _ => vec![Piece::Expr(a.clone(), prec + 1)],
            };
            pieces.push(Piece::Str(op));
            return Some(Layout { prec, pieces });
        }
        _ => return None,
    };
    let mut pieces = pieces;
    pieces.insert(1, Piece::Str(op));
    Some(Layout { prec, pieces })
}

/// `a op b op c`, each operand that binds no more tightly than the
/// operator in parentheses: `(a=b)=c`.
fn run(operands: &[Expr], op: &'static str, prec: u16) -> Layout {
    let mut pieces = Vec::with_capacity(2 * operands.len());
    for (i, operand) in operands.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Str(op));
        }
        pieces.push(Piece::Expr(operand.clone(), prec + 1));
    }
    Layout { prec, pieces }
}

/// `e[[i,j]]`.
fn part(args: &[Expr]) -> Option<Layout> {
    let (e, parts) = args.split_first()?;
    if parts.is_empty() {
        return None;
    }
    let mut pieces = vec![Piece::Expr(e.clone(), CALL), Piece::Str("[[")];
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Str(","));
        }
        pieces.push(Piece::Expr(p.clone(), 0));
    }
    pieces.push(Piece::Str("]]"));
    Some(Layout { prec: CALL, pieces })
}

/// `a;b`, and `a;` for `CompoundExpression[a, Null]`.
fn compound(args: &[Expr]) -> Option<Layout> {
    if args.len() < 2 {
        return None;
    }
    let mut pieces = Vec::with_capacity(2 * args.len());
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            pieces.push(Piece::Str(";"));
        }
        if i + 1 < args.len() || !arg.is_symbol(system::Null) {
            pieces.push(Piece::Expr(arg.clone(), COMPOUND + 1));
        }
    }
    Some(Layout {
        prec: COMPOUND,
        pieces,
    })
}

/// `f\text{::}\text{tag}`, with one or two tags.
fn message_name(args: &[Expr]) -> Option<Layout> {
    let (f, tags) = args.split_first()?;
    f.as_symbol()?;
    if !(1..=2).contains(&tags.len()) {
        return None;
    }
    let mut pieces = vec![Piece::Expr(f.clone(), ATOM)];
    for tag in tags {
        pieces.push(Piece::Str("\\text{::}"));
        pieces.push(Piece::Text(string(tag.as_str()?)));
    }
    Some(Layout {
        prec: MESSAGE,
        pieces,
    })
}

/// A blank as Mathematica writes it: `\_` and `\_\_` alone, otherwise as
/// text with its pattern name and head, `\text{x$\_$h}`, and a dot for an
/// optional one, `\text{x$\_$.}`. `None` for a blank whose head is not a
/// symbol.
fn blank_text(
    name: Option<SymbolId>,
    blank: SymbolId,
    args: &[Expr],
    optional: bool,
    names: &mut ShortNames<'_>,
) -> Option<String> {
    let underscores = match blank {
        system::Blank => "\\_",
        system::BlankSequence => "\\_\\_",
        system::BlankNullSequence => "\\_\\_\\_",
        _ => return None,
    };
    let head = match args {
        [] => None,
        [h] => Some(h.as_symbol()?),
        _ => return None,
    };
    if name.is_none() && head.is_none() && !optional {
        return Some(underscores.to_owned());
    }
    let mut text = Text::new();
    // Each name as its symbol reads: `\text{$\alpha\_$}` for `alpha_`.
    let mut name_of = |text: &mut Text, id: SymbolId| {
        let name = id.name();
        if !names.prints_short(id) {
            text.chars(name.as_str());
        } else if name.context() != "System`" && GREEK_NAMES.contains(&name.short()) {
            match name.short() {
                "omicron" => text.put(false, "o"),
                greek => text.put(true, &format!("\\{greek}")),
            }
        } else {
            text.chars(name.short());
        }
    };
    if let Some(name) = name {
        name_of(&mut text, name);
    }
    text.put(true, underscores);
    if let Some(head) = head {
        name_of(&mut text, head);
    }
    if optional {
        text.put(false, ".");
    }
    Some(text.finish())
}

/// The blank `e` is, as its head and arguments.
fn as_blank(e: &Expr) -> Option<(SymbolId, &[Expr])> {
    let head = e.head()?.as_symbol()?;
    matches!(
        head,
        system::Blank | system::BlankSequence | system::BlankNullSequence
    )
    .then(|| (head, e.args()))
}

/// `(e)`, whatever `e` is.
fn parenthesized(e: &Expr) -> Vec<Piece> {
    vec![
        Piece::Open(Bracket::Paren),
        Piece::Expr(e.clone(), 0),
        Piece::Close(Bracket::Paren),
    ]
}

/// Whether `e` is `_`, `__` or `___`.
fn headless_blank(e: &Expr) -> bool {
    as_blank(e).is_some_and(|(_, args)| args.is_empty())
}

/// `\text{x$\_$h}`, or `x:p`.
fn pattern(args: &[Expr], names: &mut ShortNames<'_>) -> Option<Layout> {
    let [name, p] = args else {
        return None;
    };
    let id = name.as_symbol()?;
    if let Some((blank, blank_args)) = as_blank(p)
        && let Some(text) = blank_text(Some(id), blank, blank_args, false, names)
    {
        return Some(Layout::atom(text));
    }
    Some(Layout {
        prec: PATTERN,
        pieces: vec![
            Piece::Expr(name.clone(), ATOM),
            Piece::Str(":"),
            Piece::Expr(p.clone(), PATTERN + 1),
        ],
    })
}

/// `\text{x$\_$.}`, `\text{$\_$.}`; `p:d`.
fn optional(args: &[Expr], names: &mut ShortNames<'_>) -> Option<Layout> {
    match args {
        [p] => {
            // Only a single blank without a head has the form `_.`.
            let bare = |e: &Expr| e.has_head(system::Blank) && e.args().is_empty();
            let text = if bare(p) {
                blank_text(None, system::Blank, &[], true, names)?
            } else if p.has_head(system::Pattern)
                && let [name, b] = p.args()
                && bare(b)
            {
                blank_text(Some(name.as_symbol()?), system::Blank, &[], true, names)?
            } else {
                return None;
            };
            Some(Layout::atom(text))
        }
        [p, default] => {
            let named = p.has_head(system::Pattern)
                && p.args().len() == 2
                && p.args()[0].as_symbol().is_some();
            if !named && as_blank(p).is_none() {
                return None;
            }
            Some(Layout {
                prec: OPTIONAL,
                pieces: vec![
                    Piece::Expr(p.clone(), OPTIONAL + 1),
                    Piece::Str(":"),
                    Piece::Expr(default.clone(), OPTIONAL),
                ],
            })
        }
        _ => None,
    }
}

/// `\text{$\#$1}`, `\text{$\#$name}`, `\text{$\#\#$2}`.
fn slot(head: SymbolId, args: &[Expr]) -> Option<Layout> {
    let [arg] = args else {
        return None;
    };
    let mut text = Text::new();
    text.put(
        true,
        if head == system::Slot {
            "\\#"
        } else {
            "\\#\\#"
        },
    );
    if let Some(n) = arg.as_number().and_then(Number::as_integer) {
        if n.is_negative() {
            return None;
        }
        text.put(false, &n.to_string());
    } else {
        // Mathematica writes `SlotSequence["a"]` as a call.
        text.chars(arg.as_str().filter(|_| head == system::Slot)?);
    }
    Some(Layout::atom(text.finish()))
}

/// `\%`, `\%\%` for `Out[]`, `Out[-2]`; `\text{$\%$3}` for `Out[3]`.
fn out(args: &[Expr]) -> Option<Layout> {
    let n = match args {
        [] => -1,
        [n] => n.as_number()?.as_integer()?.to_i64()?,
        _ => return None,
    };
    if n > 0 {
        let mut text = Text::new();
        text.put(true, "\\%");
        text.put(false, &n.to_string());
        return Some(Layout::atom(text.finish()));
    }
    let count = usize::try_from(n.checked_neg()?).ok().filter(|&k| k >= 1)?;
    Some(Layout::atom("\\%".repeat(count)))
}

/// `f\text{/:}g=b`, `f\text{/:}g\text{:=}b`, `f\text{/:}g\text{=.}`.
fn tag_set(head: SymbolId, args: &[Expr]) -> Option<Layout> {
    let (op, operands) = match (head, args) {
        (system::TagSet, [_, _, _]) => ("=", args),
        (system::TagSetDelayed, [_, _, _]) => ("\\text{:=}", args),
        (system::TagUnset, [_, _]) => ("\\text{=.}", args),
        _ => return None,
    };
    let mut pieces = vec![
        Piece::Expr(operands[0].clone(), SET + 1),
        Piece::Str("\\text{/:}"),
        Piece::Expr(operands[1].clone(), SET + 1),
        Piece::Str(op),
    ];
    if let Some(value) = operands.get(2) {
        pieces.push(Piece::Expr(value.clone(), SET + 1));
    }
    Some(Layout { prec: SET, pieces })
}

/// `a<b\leq c`: comparisons only, as Mathematica writes them.
fn inequality(args: &[Expr]) -> Option<Layout> {
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return None;
    }
    let mut pieces = Vec::with_capacity(args.len());
    for (i, arg) in args.iter().enumerate() {
        if i % 2 == 0 {
            pieces.push(Piece::Expr(arg.clone(), COMPARE + 1));
            continue;
        }
        let op = match arg.as_symbol()? {
            system::Equal => "=",
            system::Unequal => "\\neq",
            system::Less => "<",
            system::LessEqual => "\\leq",
            system::Greater => ">",
            system::GreaterEqual => "\\geq",
            _ => return None,
        };
        pieces.push(Piece::Str(op));
    }
    Some(Layout {
        prec: COMPARE,
        pieces,
    })
}

/// `body\&`, and `x\mapsto body` where Mathematica writes
/// `x\unicode{f4a1}body`, which only MathJax reads.
fn function(args: &[Expr]) -> Option<Layout> {
    match args {
        [body] => Some(Layout {
            prec: FUNCTION,
            pieces: vec![Piece::Expr(body.clone(), FUNCTION + 1), Piece::Str("\\&")],
        }),
        [params, body] => {
            // The body of `|->` takes in an assignment, `x\mapsto a=b`, as
            // Mathematica reads `x |-> a = b`; the function then binds as
            // loosely as the assignment: `(x\mapsto a=b)=c`. So may one
            // with a body `y\mapsto ...`, without looking further down.
            let nested = body.has_head(system::Function) && body.args().len() == 2;
            let prec = if nested || assignment(body) {
                SET
            } else {
                FUNCTION
            };
            Some(Layout {
                prec,
                pieces: vec![
                    Piece::Expr(params.clone(), ATOM),
                    Piece::Str("\\mapsto"),
                    Piece::Expr(body.clone(), prec),
                ],
            })
        }
        _ => None,
    }
}

/// Whether `e` is written as an assignment, `a=b` or `f\text{/:}g=b`.
fn assignment(e: &Expr) -> bool {
    match e.head().and_then(Expr::as_symbol) {
        Some(system::Set | system::SetDelayed | system::UpSet | system::UpSetDelayed) => {
            e.args().len() == 2
        }
        Some(system::TagSet | system::TagSetDelayed) => e.args().len() == 3,
        Some(system::TagUnset) => e.args().len() == 2,
        _ => false,
    }
}

/// `f'`, `f''`, `f^{(3)}`, `f^{(1,0)}`: `Derivative[n][f]`.
fn derivative(head: &Expr, args: &[Expr]) -> Option<Layout> {
    let ([f], orders) = (args, head.args()) else {
        return None;
    };
    if !head.has_head(system::Derivative) || orders.is_empty() {
        return None;
    }
    let mut pieces = vec![Piece::Expr(f.clone(), POWER + 1), Piece::Tall];
    let order = |n: i64| orders[0].as_number() == Some(&Number::from(n));
    if orders.len() == 1 && order(1) {
        pieces.push(Piece::Str("'"));
    } else if orders.len() == 1 && order(2) {
        pieces.push(Piece::Str("''"));
    } else {
        pieces.push(Piece::Str("^{("));
        for (i, n) in orders.iter().enumerate() {
            if i > 0 {
                pieces.push(Piece::Str(","));
            }
            pieces.push(Piece::Expr(n.clone(), 0));
        }
        pieces.push(Piece::Str(")}"));
    }
    Some(Layout {
        prec: POWER,
        pieces,
    })
}
