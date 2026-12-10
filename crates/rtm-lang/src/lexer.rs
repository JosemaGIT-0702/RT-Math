// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lexer: source text to tokens.
//!
//! Tokens are read one at a time, on demand; nothing is collected. Each
//! token borrows its text from the source unless an escape changed it.
//! Where Mathematica decides something at the level of characters, the
//! lexer follows it (checked with Mathematica 2026-12-09):
//!
//! - A `.` followed by a digit starts a number, even after an operator that
//!   ends in a dot: `a.5` is `a` times `0.5` and `x=.5` sets `x` to `0.5`.
//!   A number takes one point only, and not one followed by another point:
//!   `1.5.2` is `1.5` times `0.2`, and `1..2` is `1..` (`Repeated`) times 2.
//! - A number literal has the shape
//!   ``[base^^] digits [. digits] [` [precision]] [*^ [sign] digits]``
//!   and is read by `rtm-num`. Exponents written `1.5e3` are not literals:
//!   that is `1.5` times the symbol `e3`.
//! - `x_h`, `x__`, `_.` are one token each: `x_ h` is a pattern times `h`.
//!   `_.` is taken greedily, so `_..` is an error, as in Mathematica.
//! - `#3`, `##2`, `#name`, `%`, `%%`, `%5` are one token each.
//! - A backslash at the end of a line continues the line, even inside a
//!   token: Mathematica splits long numbers that way.
//! - A letter-like character alone is a built-in symbol (`π` is `Pi`,
//!   `ⅈ` is `I`); inside a name it is a letter (`aπ` is a symbol).
//!
//! Differences from Mathematica: `∞` and `°` never join a name (`a∞b` is
//! three tokens; in Mathematica it is one symbol), because a symbol name
//! holds only letters, digits and `$`. `→` (U+2192) reads as `\[Rule]`,
//! where Mathematica reads `\[RightArrow]`, which has no built-in meaning
//! (RFC 0002, "Parser implementation"). A backslash before `\r\n` continues
//! the line in strings as well (Mathematica keeps the `\n`).

use std::borrow::Cow;

use rtm_num::{Integer, Number};

use crate::chars;
use crate::error::{ErrorKind, ParseError, Unclosed};
use crate::span::Span;

#[cfg(test)]
mod tests;

/// A token and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token<'s> {
    /// What the token is.
    pub kind: TokenKind<'s>,
    /// Where it is in the source.
    pub span: Span,
    /// Whether whitespace or a comment comes right before it. `x_h` and
    /// `x_ h` differ in this.
    pub space_before: bool,
    /// Whether a line break comes before it, outside comments and line
    /// continuations. A line break can end a statement.
    pub newline_before: bool,
}

/// The kinds of token.
///
/// Names are kept as written, with escapes decoded: `` `b`` (relative to
/// `$Context`) and ``a`b`` (full name) are resolved by the parser. The only
/// names the lexer completes are the letter-like built-ins, which become
/// ``System`Pi``, ``System`I`` and so on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind<'s> {
    /// A symbol name: `x`, ``a`b``, `` `b``, `α`.
    Symbol(Cow<'s, str>),
    /// A number literal: `12`, `1.5`, ``1.5`30``, `16^^FF`, `1.2*^-5`.
    /// Never negative: `-2` is a minus and a number.
    Number(Number),
    /// A string literal, with its escapes decoded. Unknown named
    /// characters such as `\[Bullet]` are kept as that text.
    String(Cow<'s, str>),
    /// A blank or named pattern: `_`, `x__`, `x_h`, `_.`.
    Blank(Blank<'s>),
    /// `#`, `#3`, `#name` or `#"name"`.
    Slot(SlotArg<'s>),
    /// `##` or `##3`.
    SlotSequence(Integer),
    /// `%`, `%%` or `%5`.
    Out(OutArg),
    /// An operator or bracket.
    Op(Op),
    /// The end of the input.
    Eof,
}

/// A pattern token: `name _{1,3} head` or `name _.`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blank<'s> {
    /// The pattern name: `x` in `x_`.
    pub name: Option<Cow<'s, str>>,
    /// One, two or three underscores.
    pub kind: BlankKind,
    /// The head: `h` in `x_h`.
    pub head: Option<Cow<'s, str>>,
    /// Whether it is `_.` (`Optional` with a default value).
    pub optional: bool,
}

/// How many underscores a blank has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlankKind {
    /// `_`: `Blank`.
    Blank,
    /// `__`: `BlankSequence`.
    Sequence,
    /// `___`: `BlankNullSequence`.
    NullSequence,
}

/// The argument of a `#` slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotArg<'s> {
    /// `#` (1) or `#3`.
    Index(Integer),
    /// `#name` or `#"name"`.
    Name(Cow<'s, str>),
}

/// The argument of a `%` (`Out`) token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutArg {
    /// `%`: the last output, `Out[]`.
    Last,
    /// `%%`, `%%%`, …: the output that many lines back, `Out[-n]` (n ≥ 2).
    Back(usize),
    /// `%5`: output line 5, `Out[5]`.
    Line(Integer),
}

macro_rules! ops {
    ($($(#[$doc:meta])* $name:ident = $text:literal,)*) => {
        /// An operator or bracket, named after how it is spelled: what it
        /// means depends on where it stands (`-` negates or subtracts), which
        /// is the parser's business.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Op {
            $(#[doc = concat!("`", $text, "`")] #[doc = ""] $(#[$doc])* $name,)*
        }

        impl Op {
            /// Every operator, in declaration order.
            pub const ALL: &[Op] = &[$(Op::$name,)*];

            /// How the operator is written. The Unicode operators give their
            /// named-character form, such as `\[Rule]`.
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Op::$name => $text,)*
                }
            }
        }
    };
}

ops! {
    LParen = "(",
    RParen = ")",
    LBracket = "[",
    RBracket = "]",
    /// Opens a part: the closing `]]` is two `]` tokens.
    LPart = "[[",
    LBrace = "{",
    RBrace = "}",
    LAssoc = "<|",
    RAssoc = "|>",
    Comma = ",",
    Semi = ";",
    SemiSemi = ";;",
    Colon = ":",
    ColonColon = "::",
    ColonEqual = ":=",
    ColonGreater = ":>",
    Equal = "=",
    EqualEqual = "==",
    EqualEqualEqual = "===",
    EqualBangEqual = "=!=",
    EqualDot = "=.",
    Bang = "!",
    BangBang = "!!",
    BangEqual = "!=",
    Plus = "+",
    PlusPlus = "++",
    PlusEqual = "+=",
    Minus = "-",
    MinusMinus = "--",
    MinusEqual = "-=",
    MinusGreater = "->",
    Star = "*",
    StarStar = "**",
    StarEqual = "*=",
    Slash = "/",
    SlashSlash = "//",
    SlashDot = "/.",
    SlashSlashDot = "//.",
    SlashAt = "/@",
    SlashSlashAt = "//@",
    SlashSemi = "/;",
    SlashColon = "/:",
    SlashEqual = "/=",
    SlashSlashEqual = "//=",
    SlashStar = "/*",
    Caret = "^",
    CaretEqual = "^=",
    CaretColonEqual = "^:=",
    Dot = ".",
    DotDot = "..",
    DotDotDot = "...",
    Less = "<",
    LessEqual = "<=",
    LessGreater = "<>",
    LessLess = "<<",
    LessMinusGreater = "<->",
    Greater = ">",
    GreaterEqual = ">=",
    GreaterGreater = ">>",
    GreaterGreaterGreater = ">>>",
    Bar = "|",
    BarBar = "||",
    BarMinusGreater = "|->",
    Amp = "&",
    AmpAmp = "&&",
    At = "@",
    AtAt = "@@",
    AtAtAt = "@@@",
    AtStar = "@*",
    Tilde = "~",
    TildeTilde = "~~",
    Question = "?",
    QuestionQuestion = "??",
    Quote = "'",
    /// Also `→` (U+2192).
    Rule = "\\[Rule]",
    /// Also `⧴` (U+29F4).
    RuleDelayed = "\\[RuleDelayed]",
    /// `∈`.
    Element = "\\[Element]",
    /// `∂`.
    PartialD = "\\[PartialD]",
}

/// The ASCII operator at the start of `rest`, longest match first, and its
/// length in bytes.
fn ascii_op(rest: &[u8]) -> Option<(Op, usize)> {
    use Op::*;
    let (op, len) = match rest {
        [b'(', ..] => (LParen, 1),
        [b')', ..] => (RParen, 1),
        [b'[', b'[', ..] => (LPart, 2),
        [b'[', ..] => (LBracket, 1),
        [b']', ..] => (RBracket, 1),
        [b'{', ..] => (LBrace, 1),
        [b'}', ..] => (RBrace, 1),
        [b',', ..] => (Comma, 1),
        [b';', b';', ..] => (SemiSemi, 2),
        [b';', ..] => (Semi, 1),
        [b':', b':', ..] => (ColonColon, 2),
        [b':', b'=', ..] => (ColonEqual, 2),
        [b':', b'>', ..] => (ColonGreater, 2),
        [b':', ..] => (Colon, 1),
        [b'=', b'=', b'=', ..] => (EqualEqualEqual, 3),
        [b'=', b'!', b'=', ..] => (EqualBangEqual, 3),
        [b'=', b'=', ..] => (EqualEqual, 2),
        [b'=', b'.', ..] => (EqualDot, 2),
        [b'=', ..] => (Equal, 1),
        [b'!', b'!', ..] => (BangBang, 2),
        [b'!', b'=', ..] => (BangEqual, 2),
        [b'!', ..] => (Bang, 1),
        [b'+', b'+', ..] => (PlusPlus, 2),
        [b'+', b'=', ..] => (PlusEqual, 2),
        [b'+', ..] => (Plus, 1),
        [b'-', b'-', ..] => (MinusMinus, 2),
        [b'-', b'=', ..] => (MinusEqual, 2),
        [b'-', b'>', ..] => (MinusGreater, 2),
        [b'-', ..] => (Minus, 1),
        [b'*', b'*', ..] => (StarStar, 2),
        [b'*', b'=', ..] => (StarEqual, 2),
        [b'*', ..] => (Star, 1),
        [b'/', b'/', b'.', ..] => (SlashSlashDot, 3),
        [b'/', b'/', b'@', ..] => (SlashSlashAt, 3),
        [b'/', b'/', b'=', ..] => (SlashSlashEqual, 3),
        [b'/', b'/', ..] => (SlashSlash, 2),
        [b'/', b'.', ..] => (SlashDot, 2),
        [b'/', b'@', ..] => (SlashAt, 2),
        [b'/', b';', ..] => (SlashSemi, 2),
        [b'/', b':', ..] => (SlashColon, 2),
        [b'/', b'=', ..] => (SlashEqual, 2),
        [b'/', b'*', ..] => (SlashStar, 2),
        [b'/', ..] => (Slash, 1),
        [b'^', b':', b'=', ..] => (CaretColonEqual, 3),
        [b'^', b'=', ..] => (CaretEqual, 2),
        [b'^', ..] => (Caret, 1),
        [b'.', b'.', b'.', ..] => (DotDotDot, 3),
        [b'.', b'.', ..] => (DotDot, 2),
        [b'.', ..] => (Dot, 1),
        [b'<', b'-', b'>', ..] => (LessMinusGreater, 3),
        [b'<', b'|', ..] => (LAssoc, 2),
        [b'<', b'=', ..] => (LessEqual, 2),
        [b'<', b'>', ..] => (LessGreater, 2),
        [b'<', b'<', ..] => (LessLess, 2),
        [b'<', ..] => (Less, 1),
        [b'>', b'>', b'>', ..] => (GreaterGreaterGreater, 3),
        [b'>', b'>', ..] => (GreaterGreater, 2),
        [b'>', b'=', ..] => (GreaterEqual, 2),
        [b'>', ..] => (Greater, 1),
        [b'|', b'-', b'>', ..] => (BarMinusGreater, 3),
        [b'|', b'|', ..] => (BarBar, 2),
        [b'|', b'>', ..] => (RAssoc, 2),
        [b'|', ..] => (Bar, 1),
        [b'&', b'&', ..] => (AmpAmp, 2),
        [b'&', ..] => (Amp, 1),
        [b'@', b'@', b'@', ..] => (AtAtAt, 3),
        [b'@', b'@', ..] => (AtAt, 2),
        [b'@', b'*', ..] => (AtStar, 2),
        [b'@', ..] => (At, 1),
        [b'~', b'~', ..] => (TildeTilde, 2),
        [b'~', ..] => (Tilde, 1),
        [b'?', b'?', ..] => (QuestionQuestion, 2),
        [b'?', ..] => (Question, 1),
        [b'\'', ..] => (Quote, 1),
        _ => return None,
    };
    // A dot followed by a digit starts a number: `x=.5` is `x = .5`.
    let before_digit = rest.get(len).is_some_and(u8::is_ascii_digit);
    Some(match op {
        EqualDot if before_digit => (Equal, 1),
        SlashDot if before_digit => (Slash, 1),
        SlashSlashDot if before_digit => (SlashSlash, 2),
        _ => (op, len),
    })
}

/// A character of the source after decoding escapes and line
/// continuations.
#[derive(Debug, Clone, Copy)]
struct Char {
    c: char,
    /// Bytes it takes in the source, escapes and continuations included.
    len: usize,
    /// Whether its bytes are not simply its UTF-8 encoding, so that text
    /// containing it cannot be borrowed from the source.
    escaped: bool,
}

/// The text of a token, borrowed from the source until an escape forces a
/// copy.
struct Text {
    start: usize,
    owned: Option<String>,
}

impl Text {
    fn new(start: usize) -> Text {
        Text { start, owned: None }
    }

    /// Adds `ch`, which starts at `pos` in `src`.
    fn push(&mut self, src: &str, pos: usize, ch: Char) {
        match &mut self.owned {
            Some(s) => s.push(ch.c),
            None if ch.escaped => {
                let mut s = src[self.start..pos].to_owned();
                s.push(ch.c);
                self.owned = Some(s);
            }
            None => {}
        }
    }

    fn finish(self, src: &str, end: usize) -> Cow<'_, str> {
        match self.owned {
            Some(s) => Cow::Owned(s),
            None => Cow::Borrowed(&src[self.start..end]),
        }
    }
}

/// Whether `c` can start a name part: a letter or `$`. The same rule as
/// `rtm-core`'s symbol table.
pub(crate) fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '$'
}

/// Whether `c` can continue a name part: a letter, a digit or `$`.
pub(crate) fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '$'
}

/// The length of the line break at the start of `rest`, if there is one.
fn newline_len(rest: &[u8]) -> Option<usize> {
    match rest {
        [b'\r', b'\n', ..] => Some(2),
        [b'\n' | b'\r', ..] => Some(1),
        _ => None,
    }
}

/// Splits source text into tokens.
///
/// ```
/// use rtm_lang::lexer::{Lexer, Op, TokenKind};
///
/// let mut lexer = Lexer::new("f[x_] := 2 x");
/// let mut kinds = Vec::new();
/// loop {
///     let token = lexer.next_token().unwrap();
///     if token.kind == TokenKind::Eof {
///         break;
///     }
///     kinds.push(token.kind);
/// }
/// assert_eq!(kinds.len(), 7);
/// assert_eq!(kinds[1], TokenKind::Op(Op::LBracket));
/// assert_eq!(kinds[4], TokenKind::Op(Op::ColonEqual));
/// ```
#[derive(Debug, Clone)]
pub struct Lexer<'s> {
    src: &'s str,
    pos: usize,
}

impl<'s> Lexer<'s> {
    /// A lexer at the start of `src`. A leading byte order mark is skipped.
    pub fn new(src: &'s str) -> Lexer<'s> {
        let pos = if src.starts_with('\u{FEFF}') {
            '\u{FEFF}'.len_utf8()
        } else {
            0
        };
        Lexer { src, pos }
    }

    /// The next token. At the end of the input this is
    /// [`TokenKind::Eof`], again on every call.
    ///
    /// # Errors
    ///
    /// The first error in the input; see [`ErrorKind`]. After an error the
    /// lexer's position is unspecified.
    pub fn next_token(&mut self) -> Result<Token<'s>, ParseError> {
        let (space_before, newline_before) = self.skip_trivia()?;
        let start = self.pos;
        let kind = self.token_kind()?;
        Ok(Token {
            kind,
            span: Span::new(start, self.pos),
            space_before,
            newline_before,
        })
    }

    /// The file name after `<<`, `>>` or `>>>`, as a string token: a
    /// string literal, or the text up to the first character that cannot
    /// be part of a file name, taken as written (`<<a/b.m` is
    /// `Get["a/b.m"]`, `<<C:\x.m` keeps its backslash). As in Mathematica,
    /// a file name holds letters, digits, `` $`/.\!-_:*~? `` and balanced
    /// `[ ]`, and ends at whitespace, `;`, `,` or a closing bracket.
    /// `None` if no file name follows.
    ///
    /// # Errors
    ///
    /// The errors of a string literal, or another character right after
    /// the name (`<<a(b)`), as in Mathematica.
    pub fn file_name(&mut self) -> Result<Option<Token<'s>>, ParseError> {
        let bytes = self.src.as_bytes();
        let space_before = matches!(bytes.get(self.pos), Some(b' ' | b'\t'));
        while let Some(b' ' | b'\t') = bytes.get(self.pos) {
            self.pos += 1;
        }
        if bytes.get(self.pos) == Some(&b'"') {
            return self.next_token().map(Some);
        }
        let start = self.pos;
        let mut depth = 0usize;
        for c in self.src[start..].chars() {
            match c {
                '[' => depth += 1,
                ']' if depth > 0 => depth -= 1,
                c if c.is_alphanumeric() || "$`/.\\!-_:*~?".contains(c) => {}
                _ => break,
            }
            self.pos += c.len_utf8();
        }
        if self.pos == start {
            return Ok(None);
        }
        if let Some(c) = self.src[self.pos..].chars().next()
            && !c.is_whitespace()
            && !matches!(c, ';' | ',' | ')' | ']' | '}')
        {
            let kind = ErrorKind::Unexpected {
                found: format!("`{c}`").into(),
                expected: "the end of the file name",
            };
            return Err(ParseError::new(
                kind,
                Span::new(self.pos, self.pos + c.len_utf8()),
            ));
        }
        Ok(Some(Token {
            kind: TokenKind::String(Cow::Borrowed(&self.src[start..self.pos])),
            span: Span::new(start, self.pos),
            space_before,
            newline_before: false,
        }))
    }

    // --- Characters -------------------------------------------------------

    /// The character at `pos`, after line continuations and escapes.
    fn char_at(&self, pos: usize) -> Result<Option<Char>, ParseError> {
        let bytes = self.src.as_bytes();
        let mut at = pos;
        loop {
            let Some(&b) = bytes.get(at) else {
                return if at == pos {
                    Ok(None)
                } else {
                    Err(incomplete_continuation(pos, at))
                };
            };
            if b != b'\\' {
                let c = if b.is_ascii() {
                    char::from(b)
                } else {
                    self.src[at..].chars().next().unwrap_or_default()
                };
                let len = at - pos + c.len_utf8();
                return Ok(Some(Char {
                    c,
                    len,
                    escaped: at != pos,
                }));
            }
            match newline_len(&bytes[at + 1..]) {
                Some(n) => at += 1 + n,
                None => {
                    let (c, len) = self.code_escape(at)?;
                    return Ok(Some(Char {
                        c,
                        len: at - pos + len,
                        escaped: true,
                    }));
                }
            }
        }
    }

    /// The escape at `at` that names a character: `\[Name]`, `\:xxxx`,
    /// `\.xx` or `\|xxxxxx`. Returns the character and the escape's length.
    fn code_escape(&self, at: usize) -> Result<(char, usize), ParseError> {
        let bytes = self.src.as_bytes();
        match bytes.get(at + 1) {
            Some(b'[') => self.named_escape(at),
            Some(b':') => self.hex_escape(at, 4),
            Some(b'.') => self.hex_escape(at, 2),
            Some(b'|') => self.hex_escape(at, 6),
            Some(&b) if chars::box_escape(b).is_some() => {
                Err(ParseError::new(ErrorKind::BoxSyntax, Span::new(at, at + 2)))
            }
            Some(_) => {
                let next = self.src[at + 1..].chars().next().map_or(1, char::len_utf8);
                Err(ParseError::new(
                    ErrorKind::InvalidEscape,
                    Span::new(at, at + 1 + next),
                ))
            }
            None => Err(incomplete_continuation(at, at + 1)),
        }
    }

    /// `\[Name]` at `at`.
    fn named_escape(&self, at: usize) -> Result<(char, usize), ParseError> {
        let bytes = self.src.as_bytes();
        let name_start = at + 2;
        let name_len = bytes[name_start..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric())
            .count();
        let name_end = name_start + name_len;
        if bytes.get(name_end) != Some(&b']') {
            return Err(ParseError::new(
                ErrorKind::InvalidEscape,
                Span::new(at, name_end),
            ));
        }
        let name = &self.src[name_start..name_end];
        match chars::named(name) {
            Some(c) => Ok((c, name_end + 1 - at)),
            None => Err(ParseError::new(
                ErrorKind::UnknownNamedCharacter(name.into()),
                Span::new(at, name_end + 1),
            )),
        }
    }

    /// `\:xxxx`, `\.xx` or `\|xxxxxx` at `at`, with `digits` hex digits.
    fn hex_escape(&self, at: usize, digits: usize) -> Result<(char, usize), ParseError> {
        let bytes = self.src.as_bytes();
        let hex = &bytes[at + 2..];
        let found = hex
            .iter()
            .take(digits)
            .take_while(|b| b.is_ascii_hexdigit())
            .count();
        let error = |end| ParseError::new(ErrorKind::InvalidEscape, Span::new(at, end));
        if found < digits {
            return Err(error(at + 2 + found));
        }
        let text = &self.src[at + 2..at + 2 + digits];
        u32::from_str_radix(text, 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| (c, 2 + digits))
            .ok_or_else(|| error(at + 2 + digits))
    }

    fn peek(&self) -> Result<Option<Char>, ParseError> {
        self.char_at(self.pos)
    }

    fn peek_char(&self) -> Result<Option<char>, ParseError> {
        Ok(self.peek()?.map(|ch| ch.c))
    }

    /// The character after the next one.
    fn peek_second(&self) -> Result<Option<char>, ParseError> {
        match self.peek()? {
            Some(ch) => Ok(self.char_at(self.pos + ch.len)?.map(|second| second.c)),
            None => Ok(None),
        }
    }

    /// Whether the next two characters are `a` and `b`.
    fn peek_pair(&self, a: char, b: char) -> Result<bool, ParseError> {
        Ok(self.peek_char()? == Some(a) && self.peek_second()? == Some(b))
    }

    /// Consumes `ch`, the next character, adding it to `text`.
    fn take(&mut self, text: &mut Text, ch: Char) {
        text.push(self.src, self.pos, ch);
        self.pos += ch.len;
    }

    /// Consumes characters while `pred` holds.
    fn take_while(&mut self, text: &mut Text, pred: fn(char) -> bool) -> Result<(), ParseError> {
        // Plain ASCII needs no decoding: while nothing has been unescaped,
        // the text is a slice of the source, so skipping is enough. A
        // non-ASCII character, or a backslash (which no `pred` accepts),
        // goes the slow way below.
        debug_assert!(!pred('\\'));
        if text.owned.is_none() {
            let bytes = self.src.as_bytes();
            while let Some(&b) = bytes.get(self.pos)
                && b.is_ascii()
                && pred(char::from(b))
            {
                self.pos += 1;
            }
        }
        while let Some(ch) = self.peek()?
            && pred(ch.c)
        {
            self.take(text, ch);
        }
        Ok(())
    }

    /// Consumes the next character if it is `c`.
    fn take_if(&mut self, text: &mut Text, c: char) -> Result<bool, ParseError> {
        match self.peek()? {
            Some(ch) if ch.c == c => {
                self.take(text, ch);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    // --- Whitespace and comments ------------------------------------------

    /// Skips whitespace, comments and line continuations. Returns whether
    /// there was whitespace or a comment, and whether there was a line
    /// break (outside comments).
    fn skip_trivia(&mut self) -> Result<(bool, bool), ParseError> {
        let bytes = self.src.as_bytes();
        let (mut space, mut newline) = (false, false);
        while let Some(&b) = bytes.get(self.pos) {
            match b {
                b' ' | b'\t' | 0x0C => {
                    space = true;
                    self.pos += 1;
                }
                b'\n' | b'\r' => {
                    space = true;
                    newline = true;
                    self.pos += 1;
                }
                b'(' if bytes.get(self.pos + 1) == Some(&b'*') => {
                    space = true;
                    self.skip_comment()?;
                }
                b'\\' => match newline_len(&bytes[self.pos + 1..]) {
                    Some(n) => {
                        let start = self.pos;
                        self.pos += 1 + n;
                        if self.pos == bytes.len() {
                            return Err(incomplete_continuation(start, self.pos));
                        }
                    }
                    None => break,
                },
                _ => break,
            }
        }
        Ok((space, newline))
    }

    /// Skips a comment, `(* ... *)`, which may contain nested comments.
    fn skip_comment(&mut self) -> Result<(), ParseError> {
        let bytes = self.src.as_bytes();
        let start = self.pos;
        let mut depth = 0usize;
        let mut at = start;
        while at < bytes.len() {
            match &bytes[at..] {
                [b'(', b'*', ..] => {
                    depth += 1;
                    at += 2;
                }
                [b'*', b')', ..] => {
                    depth -= 1;
                    at += 2;
                    if depth == 0 {
                        self.pos = at;
                        return Ok(());
                    }
                }
                _ => at += 1,
            }
        }
        Err(ParseError::new(
            ErrorKind::Incomplete(Unclosed::Comment),
            Span::new(start, bytes.len()),
        ))
    }

    // --- Tokens -----------------------------------------------------------

    fn token_kind(&mut self) -> Result<TokenKind<'s>, ParseError> {
        let start = self.pos;
        let Some(ch) = self.peek()? else {
            return Ok(TokenKind::Eof);
        };
        let c = ch.c;
        if is_name_start(c) || c == '`' {
            let name = self.symbol_name()?;
            if self.peek_char()? == Some('_') {
                return self.blank(Some(name));
            }
            return Ok(TokenKind::Symbol(match chars::letter_like_symbol(&name) {
                Some(full) => Cow::Borrowed(full),
                None => name,
            }));
        }
        if let Some(full) = chars::standalone_symbol(c) {
            self.pos += ch.len;
            return Ok(TokenKind::Symbol(Cow::Borrowed(full)));
        }
        let unicode_op = match c {
            chars::RULE | chars::RIGHT_ARROW => Some(Op::Rule),
            chars::RULE_DELAYED | chars::RULE_DELAYED_SIGN => Some(Op::RuleDelayed),
            chars::ELEMENT => Some(Op::Element),
            chars::PARTIAL_D => Some(Op::PartialD),
            _ => None,
        };
        if let Some(op) = unicode_op {
            self.pos += ch.len;
            return Ok(TokenKind::Op(op));
        }
        if ch.escaped {
            // Escapes outside strings may only give letters and the
            // characters above, never digits or operators.
            return Err(ParseError::new(
                ErrorKind::InvalidEscape,
                Span::new(start, start + ch.len),
            ));
        }
        match c {
            '0'..='9' => return self.number(),
            '.' if self.peek_second()?.is_some_and(|d| d.is_ascii_digit()) => return self.number(),
            '"' => return Ok(TokenKind::String(self.string()?)),
            '_' => return self.blank(None),
            '#' => return self.slot(),
            '%' => return self.out(),
            _ => {}
        }
        match ascii_op(&self.src.as_bytes()[start..]) {
            Some((op, len)) => {
                self.pos += len;
                Ok(TokenKind::Op(op))
            }
            None => Err(ParseError::new(
                ErrorKind::UnexpectedCharacter(c),
                Span::new(start, start + ch.len),
            )),
        }
    }

    /// A symbol name: an optional leading backtick, then name parts
    /// separated by backticks.
    fn symbol_name(&mut self) -> Result<Cow<'s, str>, ParseError> {
        let start = self.pos;
        let mut text = Text::new(start);
        let mut first = true;
        loop {
            if !self.take_if(&mut text, '`')? && !first {
                break;
            }
            match self.peek()? {
                Some(ch) if is_name_start(ch.c) => self.take(&mut text, ch),
                next => {
                    let end = self.pos + next.map_or(0, |ch| ch.len);
                    return Err(ParseError::new(
                        ErrorKind::InvalidSymbol,
                        Span::new(start, end),
                    ));
                }
            }
            self.take_while(&mut text, is_name_char)?;
            first = false;
        }
        Ok(text.finish(self.src, self.pos))
    }

    /// A number literal; see the module documentation for its shape.
    fn number(&mut self) -> Result<TokenKind<'s>, ParseError> {
        let start = self.pos;
        let mut text = Text::new(start);
        let decimal: fn(char) -> bool = |c| c.is_ascii_digit();
        self.take_while(&mut text, decimal)?;
        let mut digit = decimal;
        if self.peek_pair('^', '^')? {
            self.take_if(&mut text, '^')?;
            self.take_if(&mut text, '^')?;
            digit = |c| c.is_ascii_alphanumeric();
            self.take_while(&mut text, digit)?;
        }
        if self.peek_char()? == Some('.') && self.peek_second()? != Some('.') {
            self.take_if(&mut text, '.')?;
            self.take_while(&mut text, digit)?;
        }
        if self.take_if(&mut text, '`')? {
            self.take_if(&mut text, '`')?; // accuracy: rtm-num explains the error
            self.take_while(&mut text, decimal)?;
            if self.peek_char()? == Some('.') && self.peek_second()? != Some('.') {
                self.take_if(&mut text, '.')?;
                self.take_while(&mut text, decimal)?;
            }
        }
        if self.peek_pair('*', '^')? {
            self.take_if(&mut text, '*')?;
            self.take_if(&mut text, '^')?;
            if !self.take_if(&mut text, '-')? {
                self.take_if(&mut text, '+')?;
            }
            self.take_while(&mut text, decimal)?;
        }
        let span = Span::new(start, self.pos);
        let literal = text.finish(self.src, self.pos);
        literal
            .parse::<Number>()
            .map(TokenKind::Number)
            .map_err(|e| ParseError::new(ErrorKind::InvalidNumber(e), span))
    }

    /// A string literal, with its escapes decoded. The source is scanned
    /// byte by byte between escapes. A named character RT-Math does not
    /// know, such as `\[Bullet]`, stays in the string as the text
    /// `\[Bullet]` (RFC 0002, "Named characters").
    fn string(&mut self) -> Result<Cow<'s, str>, ParseError> {
        let bytes = self.src.as_bytes();
        let start = self.pos;
        let content = start + 1;
        let unclosed = || {
            ParseError::new(
                ErrorKind::Incomplete(Unclosed::String),
                Span::new(start, bytes.len()),
            )
        };
        let mut owned: Option<String> = None;
        let mut at = content;
        loop {
            let stop = match bytes[at..].iter().position(|&b| b == b'"' || b == b'\\') {
                Some(i) => at + i,
                None => return Err(unclosed()),
            };
            if let Some(s) = &mut owned {
                s.push_str(&self.src[at..stop]);
            }
            if bytes[stop] == b'"' {
                self.pos = stop + 1;
                return Ok(match owned {
                    Some(s) => Cow::Owned(s),
                    None => Cow::Borrowed(&self.src[content..stop]),
                });
            }
            let s = owned.get_or_insert_with(|| self.src[content..stop].to_owned());
            let Some(&escape) = bytes.get(stop + 1) else {
                return Err(unclosed());
            };
            let mut len = 2;
            match escape {
                b'\\' => s.push('\\'),
                b'"' => s.push('"'),
                b'n' => s.push('\n'),
                b't' => s.push('\t'),
                b'r' => s.push('\r'),
                b'b' => s.push('\u{8}'),
                b'f' => s.push('\u{C}'),
                b'0'..=b'7' => {
                    // Exactly three octal digits, as Mathematica writes
                    // control characters: `\001`.
                    let digits = bytes
                        .get(stop + 1..stop + 4)
                        .filter(|d| d.iter().all(|b| (b'0'..=b'7').contains(b)));
                    let Some(digits) = digits else {
                        let span = Span::new(stop, stop + 2);
                        return Err(ParseError::new(ErrorKind::InvalidEscape, span));
                    };
                    let code = digits.iter().fold(0, |n, d| n * 8 + u32::from(d - b'0'));
                    s.push(char::from_u32(code).expect("at most 0o777"));
                    len = 4;
                }
                b' ' => s.push(' '),
                b'\'' => s.push_str("\\'"), // kept as written, as Mathematica does
                b'<' | b'>' => {}           // line-breaking hints, dropped
                b'\n' => {}                 // line continuation
                b'\r' => len += usize::from(bytes.get(stop + 2) == Some(&b'\n')),
                b'[' => match self.named_escape(stop) {
                    Ok((c, n)) => {
                        s.push(c);
                        len = n;
                    }
                    // Kept as written, so that Mathematica data with other
                    // named characters still reads.
                    Err(e) if matches!(e.kind(), ErrorKind::UnknownNamedCharacter(_)) => {
                        s.push_str(&self.src[stop..e.span().end]);
                        len = e.span().end - stop;
                    }
                    Err(e) => return Err(e),
                },
                b':' | b'.' | b'|' => {
                    let (c, n) = self.code_escape(stop)?;
                    s.push(c);
                    len = n;
                }
                b => match chars::box_escape(b) {
                    Some(c) => s.push(c),
                    None => {
                        let next = self.src[stop + 1..]
                            .chars()
                            .next()
                            .map_or(1, char::len_utf8);
                        return Err(ParseError::new(
                            ErrorKind::InvalidEscape,
                            Span::new(stop, stop + 1 + next),
                        ));
                    }
                },
            }
            at = stop + len;
        }
    }

    /// A blank: one to three underscores, then `.` (after one underscore)
    /// or a head. `name` is the pattern name already read, if any.
    fn blank(&mut self, name: Option<Cow<'s, str>>) -> Result<TokenKind<'s>, ParseError> {
        let mut count = 0;
        while count < 3 && self.peek_char()? == Some('_') {
            self.pos += 1;
            count += 1;
        }
        let kind = match count {
            1 => BlankKind::Blank,
            2 => BlankKind::Sequence,
            _ => BlankKind::NullSequence,
        };
        let mut optional = false;
        let mut head = None;
        if count == 1 && self.peek_char()? == Some('.') {
            self.pos += 1;
            optional = true;
        } else if self
            .peek_char()?
            .is_some_and(|c| is_name_start(c) || c == '`')
        {
            head = Some(self.symbol_name()?);
        }
        Ok(TokenKind::Blank(Blank {
            name,
            kind,
            head,
            optional,
        }))
    }

    /// `#`, `#n`, `#name`, `#"name"`, `##` or `##n`.
    fn slot(&mut self) -> Result<TokenKind<'s>, ParseError> {
        self.pos += 1;
        if self.peek_char()? == Some('#') {
            self.pos += 1;
            return Ok(TokenKind::SlotSequence(
                self.index()?.unwrap_or(Integer::ONE),
            ));
        }
        if let Some(n) = self.index()? {
            return Ok(TokenKind::Slot(SlotArg::Index(n)));
        }
        match self.peek_char()? {
            Some(c) if is_name_start(c) || c == '`' => {
                Ok(TokenKind::Slot(SlotArg::Name(self.symbol_name()?)))
            }
            Some('"') => Ok(TokenKind::Slot(SlotArg::Name(self.string()?))),
            _ => Ok(TokenKind::Slot(SlotArg::Index(Integer::ONE))),
        }
    }

    /// `%`, `%%`, … or `%n`.
    fn out(&mut self) -> Result<TokenKind<'s>, ParseError> {
        let bytes = self.src.as_bytes();
        let count = bytes[self.pos..].iter().take_while(|&&b| b == b'%').count();
        self.pos += count;
        if count > 1 {
            return Ok(TokenKind::Out(OutArg::Back(count)));
        }
        Ok(TokenKind::Out(match self.index()? {
            Some(n) => OutArg::Line(n),
            None => OutArg::Last,
        }))
    }

    /// Decimal digits, if any, as an integer.
    fn index(&mut self) -> Result<Option<Integer>, ParseError> {
        let mut text = Text::new(self.pos);
        let start = self.pos;
        self.take_while(&mut text, |c| c.is_ascii_digit())?;
        if self.pos == start {
            return Ok(None);
        }
        let digits = text.finish(self.src, self.pos);
        Ok(Some(digits.parse().expect("decimal digits are an integer")))
    }
}

fn incomplete_continuation(start: usize, end: usize) -> ParseError {
    ParseError::new(
        ErrorKind::Incomplete(Unclosed::LineContinuation),
        Span::new(start, end),
    )
}
