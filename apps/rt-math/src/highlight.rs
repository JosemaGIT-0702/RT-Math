// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Syntax highlighting and bracket matching for the REPL's input.
//!
//! The input is read with rtm-lang's lexer, so it is colored the way the
//! parser will read it. The colors follow Mathematica's notebooks where
//! they have one: symbols that are not ``System` `` blue (Mathematica
//! colors undefined symbols blue; without an evaluator every symbol of
//! the user's is undefined), patterns green and italic, comments grey.
//! Brackets that close nothing, or the wrong thing, are red; the bracket
//! at the cursor and its partner are highlighted.

use std::ops::Range;

use nu_ansi_term::{Color, Style};
use reedline::{Highlighter, StyledText};
use rtm_core::SymbolId;
use rtm_lang::lexer::{Lexer, Op, TokenKind};
use rtm_lang::{Contexts, ErrorKind, Unclosed};

/// What a piece of the input is, for coloring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// White space, operators, `%`, and text after an error.
    Plain,
    /// `(* ... *)`.
    Comment,
    /// A string literal, closed or not.
    String,
    /// A number literal.
    Number,
    /// A symbol that reads as a ``System` `` one.
    System,
    /// Any other symbol.
    Symbol,
    /// A pattern (`x_`, `__h`, `_.`) or a slot (`#`, `##2`, `#name`).
    Pattern,
    /// A bracket: `[`, `]`, `[[`, `{`, `}`, `(`, `)`, `<|`, `|>`.
    Bracket,
    /// The bracket at the cursor, and the one it pairs with.
    Match,
    /// What the lexer rejects, and a bracket that closes nothing or the
    /// wrong thing.
    Error,
}

impl Class {
    /// How the class is drawn.
    pub fn style(self) -> Style {
        match self {
            Class::Plain | Class::System | Class::Bracket => Style::new(),
            Class::Comment => Color::DarkGray.italic(),
            Class::String => Color::Yellow.normal(),
            Class::Number => Color::Purple.normal(),
            Class::Symbol => Color::Blue.normal(),
            Class::Pattern => Color::Green.italic(),
            Class::Match => Color::Cyan.bold(),
            Class::Error => Color::Red.bold(),
        }
    }
}

/// Splits `src` into consecutive pieces, each with its class. The pieces
/// cover all of `src`. `cursor`, a byte offset, picks the bracket whose
/// partner is shown.
///
/// Symbols are resolved as the parser would, but without creating any:
/// a name that exists on `$ContextPath` is that symbol, any other is in
/// `$Context`.
pub fn classify(src: &str, cursor: usize, contexts: &Contexts) -> Vec<(Range<usize>, Class)> {
    let mut pieces = Pieces::default();
    let mut brackets = Brackets::default();
    let mut offset = 0;
    let mut lexer = Lexer::new(src);
    loop {
        match lexer.next_token() {
            Ok(token) => {
                let span = token.span.start + offset..token.span.end + offset;
                trivia(src, pieces.end, span.start, &mut pieces);
                let class = match &token.kind {
                    TokenKind::Eof => break,
                    TokenKind::Symbol(name) => symbol_class(name, contexts),
                    TokenKind::Number(_) => Class::Number,
                    TokenKind::String(_) => Class::String,
                    TokenKind::Blank(_) | TokenKind::Slot(_) | TokenKind::SlotSequence(_) => {
                        Class::Pattern
                    }
                    TokenKind::Op(op) => brackets.class(*op, pieces.list.len()),
                    _ => Class::Plain,
                };
                pieces.push(span, class);
            }
            Err(error) => {
                let span = error.span().start + offset..error.span().end + offset;
                let start = trivia(src, pieces.end, span.start, &mut pieces);
                let rest = match error.kind() {
                    ErrorKind::Incomplete(Unclosed::String) => Some(Class::String),
                    ErrorKind::Incomplete(Unclosed::Comment) => Some(Class::Comment),
                    _ => None,
                };
                if let Some(class) = rest {
                    pieces.push(span.start..src.len(), class);
                    break;
                }
                // The error is somewhere inside the token that starts at
                // `start`. Inside a string, the string goes on to its
                // closing quote.
                let in_string = src[start..span.start].starts_with('"');
                if in_string {
                    pieces.push(start..span.start, Class::String);
                }
                // At least one character, so that reading resumes past
                // the error rather than finding it again.
                let end = span.end.max(next_char(src, span.start));
                pieces.push(span.start..end, Class::Error);
                let resume = if in_string {
                    let close = closing_quote(src, end);
                    pieces.push(end..close, Class::String);
                    close
                } else {
                    end
                };
                if resume >= src.len() {
                    break;
                }
                offset = resume;
                lexer = Lexer::new(&src[resume..]);
            }
        }
    }
    pieces.push(pieces.end..src.len(), Class::Plain);
    let mut list = pieces.list;
    brackets.finish(&mut list, cursor);
    list.retain(|(range, _)| !range.is_empty());
    list
}

/// Pieces that cover the text so far, in order.
#[derive(Default)]
struct Pieces {
    list: Vec<(Range<usize>, Class)>,
    /// Where the next piece starts.
    end: usize,
}

impl Pieces {
    /// Adds `range`, with anything skipped before it as plain text.
    fn push(&mut self, range: Range<usize>, class: Class) {
        if range.start > self.end {
            self.list.push((self.end..range.start, Class::Plain));
        }
        let start = range.start.max(self.end);
        self.end = range.end.max(start);
        self.list.push((start..self.end, class));
    }
}

/// Colors the comments in `src[from..to]`, which holds only what the lexer
/// skips (white space, comments, line continuations) unless reading
/// failed in it. Returns where the skipped text ends: `to`, or the start
/// of the token the lexer failed in.
fn trivia(src: &str, from: usize, to: usize, pieces: &mut Pieces) -> usize {
    let bytes = src.as_bytes();
    let mut at = from;
    while at < to {
        if bytes[at..].starts_with(b"(*") {
            let end = comment_end(src, at).min(to);
            pieces.push(at..end, Class::Comment);
            at = end;
        } else if bytes[at].is_ascii_whitespace() {
            at += 1;
        } else if bytes[at..].starts_with(b"\\\n") {
            at += 2;
        } else if bytes[at..].starts_with(b"\\\r\n") {
            at += 3;
        } else {
            break;
        }
    }
    at
}

/// Where the comment starting at `start` ends, after its `*)`; comments
/// nest.
fn comment_end(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut at = start;
    while at < bytes.len() {
        if bytes[at..].starts_with(b"(*") {
            depth += 1;
            at += 2;
        } else if bytes[at..].starts_with(b"*)") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    src.len()
}

/// Where the string whose text goes on at `from` ends, after its closing
/// quote; the end of `src` if it has none.
fn closing_quote(src: &str, from: usize) -> usize {
    let mut chars = src[from..].char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '"' => return from + i + 1,
            _ => {}
        }
    }
    src.len()
}

/// The offset after the character at `at`.
fn next_char(src: &str, at: usize) -> usize {
    src[at..].chars().next().map_or(at, |c| at + c.len_utf8())
}

/// Whether `name`, as written, reads as a ``System` `` symbol.
fn symbol_class(name: &str, contexts: &Contexts) -> Class {
    let context = if name.starts_with('`') {
        // `` `x `` is relative to `$Context`.
        contexts.context()
    } else if let Some(i) = name.rfind('`') {
        &name[..=i]
    } else {
        contexts
            .path()
            .find(|context| SymbolId::lookup(&format!("{context}{name}")).is_some())
            .unwrap_or(contexts.context())
    };
    if context == "System`" {
        Class::System
    } else {
        Class::Symbol
    }
}

/// Pairs brackets as they come.
#[derive(Default)]
struct Brackets {
    /// The brackets still open, innermost last: the opener, its group and
    /// how many closers it still needs (`[[` needs two `]`).
    open: Vec<(Op, usize, usize)>,
    /// The pieces of each pair of brackets: opener first, then closers.
    groups: Vec<Vec<usize>>,
    /// The groups that are closed.
    closed: Vec<bool>,
    /// The group of each bracket piece.
    of_piece: Vec<(usize, usize)>,
}

impl Brackets {
    /// The class of the operator `op`, which is about to be piece `index`.
    fn class(&mut self, op: Op, index: usize) -> Class {
        let (opens, needs) = match op {
            Op::LParen | Op::LBracket | Op::LBrace | Op::LAssoc => (true, 1),
            Op::LPart => (true, 2),
            Op::RParen | Op::RBracket | Op::RBrace | Op::RAssoc => (false, 0),
            _ => return Class::Plain,
        };
        if opens {
            let group = self.groups.len();
            self.groups.push(vec![index]);
            self.closed.push(false);
            self.of_piece.push((index, group));
            self.open.push((op, group, needs));
            return Class::Bracket;
        }
        let Some((opener, group, needs)) = self.open.last_mut() else {
            return Class::Error;
        };
        let pairs = matches!(
            (*opener, op),
            (Op::LParen, Op::RParen)
                | (Op::LBracket | Op::LPart, Op::RBracket)
                | (Op::LBrace, Op::RBrace)
                | (Op::LAssoc, Op::RAssoc)
        );
        if !pairs {
            return Class::Error;
        }
        let group = *group;
        *needs -= 1;
        if *needs == 0 {
            self.open.pop();
            self.closed[group] = true;
        }
        self.groups[group].push(index);
        self.of_piece.push((index, group));
        Class::Bracket
    }

    /// Marks the bracket at the cursor and its partner, if it has one.
    /// The bracket just after the cursor wins over the one just before.
    fn finish(self, pieces: &mut [(Range<usize>, Class)], cursor: usize) {
        let at = |pick: &dyn Fn(&Range<usize>) -> bool| {
            self.of_piece
                .iter()
                .find(|(piece, _)| pick(&pieces[*piece].0))
                .map(|&(_, group)| group)
        };
        let group =
            at(&|r| r.start <= cursor && cursor < r.end).or_else(|| at(&|r| r.end == cursor));
        if let Some(group) = group
            && self.closed[group]
        {
            for &piece in &self.groups[group] {
                pieces[piece].1 = Class::Match;
            }
        }
    }
}

/// The REPL's highlighter.
///
/// It reads with its own copy of the session's contexts, like the
/// validator: enough while nothing changes `$Context` (Phase 2 shares
/// them).
#[derive(Debug)]
pub struct InputHighlighter {
    /// The contexts names are resolved with.
    pub contexts: Contexts,
}

impl Highlighter for InputHighlighter {
    fn highlight(&self, line: &str, cursor: usize) -> StyledText {
        let mut text = StyledText::new();
        for (range, class) in classify(line, cursor, &self.contexts) {
            text.push((class.style(), line[range].to_owned()));
        }
        text
    }
}

#[cfg(test)]
mod tests;
