// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Printers: expressions to text.
//!
//! Printers use an explicit stack rather than recursion, so expressions of
//! any depth print (RFC 0002, "Parser implementation").

use core::fmt::{self, Write};
use std::collections::HashMap;

use rtm_core::{Expr, ExprKind, SymbolId, system};
use rtm_num::Number;

use crate::chars;
use crate::context::Contexts;

mod input_form;
#[cfg(test)]
mod tests;
mod tex_form;

pub use input_form::{InputForm, input_form};
pub use tex_form::{TeXForm, tex_form};

/// An expression in `FullForm`: every normal expression written as
/// `head[args]`, with no operators. Reading the text back gives the same
/// expression, except that rationals come back as the expression
/// `Rational[n, d]` until evaluated (RFC 0002, "Round trips").
///
/// The text is Mathematica's (checked 2026-12-09) except for characters
/// beyond ASCII, which are written as themselves (`α`) where Mathematica
/// writes `\[Alpha]`. Both read back the same.
///
/// ```
/// use rtm_core::{Expr, SymbolId, system};
/// use rtm_lang::{Contexts, full_form};
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let ctx = Contexts::default();
/// let x = Expr::symbol(SymbolId::intern("Global`x")?);
/// let half: rtm_num::Number = "1.5".parse()?;
/// let e = Expr::normal(system::List, [x, Expr::number(half), Expr::string("a\"b")]);
/// assert_eq!(full_form(&e, &ctx).to_string(), r#"List[x, 1.5`, "a\"b"]"#);
/// # Ok(())
/// # }
/// ```
pub fn full_form<'a>(expr: &'a Expr, ctx: &'a Contexts) -> FullForm<'a> {
    FullForm { expr, ctx }
}

/// The [`Display`](fmt::Display) of an expression in `FullForm`; see
/// [`full_form`].
#[derive(Debug, Clone, Copy)]
pub struct FullForm<'a> {
    expr: &'a Expr,
    ctx: &'a Contexts,
}

impl fmt::Display for FullForm<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        /// A normal expression being written: its arguments, the next one
        /// to write, and whether its `[` is written yet.
        struct Frame<'a> {
            args: &'a [Expr],
            next: usize,
            opened: bool,
        }
        let mut stack: Vec<Frame<'_>> = Vec::new();
        let mut names = ShortNames::new(self.ctx);
        let mut current = Some(self.expr);
        loop {
            if let Some(expr) = current.take() {
                match expr.kind() {
                    ExprKind::Normal { head, args } => {
                        stack.push(Frame {
                            args,
                            next: 0,
                            opened: false,
                        });
                        match head.kind() {
                            // A negative number as a head needs parentheses:
                            // `-1[x]` reads as `Times[-1, 1[x]]`. Mathematica
                            // writes `(-1)[x]`, but also `-1.5`[x]`, which
                            // does not read back.
                            ExprKind::Number(n) if n.is_negative() && n.as_rational().is_none() => {
                                f.write_char('(')?;
                                write_number(f, n)?;
                                f.write_char(')')?;
                            }
                            _ => {
                                current = Some(head);
                                continue;
                            }
                        }
                    }
                    // An association as Mathematica's `FullForm` shows it:
                    // `Association[Rule[a, 1]]`.
                    ExprKind::Association(a) => {
                        stack.push(Frame {
                            args: a.rules(),
                            next: 0,
                            opened: false,
                        });
                        write_symbol(f, &mut names, system::Association)?;
                    }
                    ExprKind::Symbol(id) => write_symbol(f, &mut names, id)?,
                    ExprKind::Number(n) => write_number(f, n)?,
                    ExprKind::String(s) => write_string(f, s)?,
                }
            }
            // The expression just written was the head or an argument of
            // the innermost open frame.
            let Some(frame) = stack.last_mut() else {
                return Ok(());
            };
            if !frame.opened {
                f.write_char('[')?;
                frame.opened = true;
            }
            let args = frame.args;
            if frame.next < args.len() {
                if frame.next > 0 {
                    f.write_str(", ")?;
                }
                current = Some(&args[frame.next]);
                frame.next += 1;
            } else {
                f.write_char(']')?;
                stack.pop();
            }
        }
    }
}

/// A symbol by its short name when that reads back as the same symbol,
/// otherwise by its full name.
/// Which symbols print by their short name, remembered for one print:
/// [`Contexts::prints_short`] looks names up in the symbol table, and a
/// large expression repeats a few symbols many times.
pub(crate) struct ShortNames<'a> {
    ctx: &'a Contexts,
    known: HashMap<SymbolId, bool>,
}

impl<'a> ShortNames<'a> {
    pub(crate) fn new(ctx: &'a Contexts) -> ShortNames<'a> {
        ShortNames {
            ctx,
            known: HashMap::new(),
        }
    }

    fn prints_short(&mut self, id: SymbolId) -> bool {
        let ctx = self.ctx;
        *self.known.entry(id).or_insert_with(|| ctx.prints_short(id))
    }
}

fn write_symbol(f: &mut impl Write, names: &mut ShortNames<'_>, id: SymbolId) -> fmt::Result {
    let name = id.name();
    f.write_str(if names.prints_short(id) {
        name.short()
    } else {
        name.as_str()
    })
}

/// A number in `FullForm`: `-7`, `Rational[1, 3]`, ``1.5` `` (machine),
/// ``1.5`30.`` (arbitrary precision), `Complex[1, 2]`.
fn write_number(f: &mut impl Write, n: &Number) -> fmt::Result {
    if n.is_complex() {
        f.write_str("Complex[")?;
        write_number(f, &n.re())?;
        f.write_str(", ")?;
        write_number(f, &n.im())?;
        return f.write_char(']');
    }
    if let Some(r) = n.as_rational() {
        return write!(f, "Rational[{}, {}]", r.numer(), r.denom());
    }
    if let Some(x) = n.as_real()
        && x.is_machine()
    {
        // A machine real carries an empty precision mark: 1.5`, 1.`*^20.
        let text = x.to_string();
        let (mantissa, exponent) = text.split_at(text.find("*^").unwrap_or(text.len()));
        return write!(f, "{mantissa}`{exponent}");
    }
    write!(f, "{n}")
}

/// A string literal, readable by both RT-Math and Mathematica.
///
/// - `"` and `\` are escaped, as are `\n`, `\t`, `\r`, `\b` and `\f`.
///   Other control characters are written as three octal digits (`\001`),
///   as Mathematica does.
/// - Private-use characters are written as their names (`\[Rule]`), as box
///   escapes (`\(`) or in hexadecimal (`\:f8ff`).
/// - A backslash that starts an unknown named character such as
///   `\[Bullet]` is written as is: the lexer keeps such names as text, so
///   the string reads back unchanged, and Mathematica reads the character
///   the text was written for.
/// - Every other character is written as itself.
pub(crate) fn write_string(f: &mut impl Write, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for (i, c) in s.char_indices() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' if starts_unknown_name(&s[i + 1..]) => f.write_char('\\')?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            '\t' => f.write_str("\\t")?,
            '\r' => f.write_str("\\r")?,
            '\u{8}' => f.write_str("\\b")?,
            '\u{C}' => f.write_str("\\f")?,
            c if c.is_control() => write!(f, "\\{:03o}", u32::from(c))?,
            c if chars::is_private_use(c) => {
                if let Some(name) = chars::name_of(c) {
                    write!(f, "\\[{name}]")?;
                } else if let Some(letter) = chars::box_escape_letter(c) {
                    write!(f, "\\{}", char::from(letter))?;
                } else if u32::from(c) <= 0xFFFF {
                    write!(f, "\\:{:04x}", u32::from(c))?;
                } else {
                    write!(f, "\\|{:06x}", u32::from(c))?;
                }
            }
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

/// Whether `rest` starts with `[Name]` for a name the lexer does not know.
fn starts_unknown_name(rest: &str) -> bool {
    let Some(rest) = rest.strip_prefix('[') else {
        return false;
    };
    let len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    rest.as_bytes().get(len) == Some(&b']') && chars::named(&rest[..len]).is_none()
}
