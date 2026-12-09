// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parser: tokens to expressions.
//!
//! So far it reads `FullForm`: symbols, numbers (with a minus sign:
//! `-2`), strings, `h[args]` with any expression as head (`f[a][b]`) and
//! `{args}`. Operators come next (RFC 0002, "Parser implementation").
//!
//! Rules taken from Mathematica (checked 2026-12-09):
//!
//! - An empty argument is `Null`: `f[a,]` is `f[a, Null]` and `{,}` is
//!   `{Null, Null}` (Mathematica also warns; warnings come later).
//! - A line break ends a statement when the expression is complete and no
//!   bracket is open: `f` ⏎ `[a]` is two statements, while inside brackets
//!   line breaks are spaces.
//! - A minus before a number gives a negative number, with or without
//!   space between them: `- 2` is `-2`.

use rtm_core::{Expr, system};

use crate::context::Contexts;
use crate::error::{ErrorKind, ParseError, Unclosed};
use crate::lexer::{Lexer, Op, Token, TokenKind};
use crate::span::Span;

#[cfg(test)]
mod tests;

/// The deepest nesting of brackets the parser accepts. The parser is
/// recursive; deeper input is an error rather than a stack overflow.
///
/// Each level takes about 430 bytes of stack in a release build and
/// 3.2 KB in a debug build (measured 2026-12-09, Apple Silicon), so 256
/// levels fit easily in a 2 MiB thread stack, Rust's default for new
/// threads. Provisional: the limit is settled with the operator parser.
pub const MAX_DEPTH: usize = 256;

/// A statement read from the source: one top-level expression.
#[derive(Debug, Clone)]
pub struct Parsed {
    /// The expression.
    pub expr: Expr,
    /// Where it is in the source.
    pub span: Span,
}

/// Reads statements one at a time.
///
/// Symbols are resolved with the [`Contexts`] passed for each statement,
/// so that a statement such as `BeginPackage[...]`, once evaluated, can
/// change how the next one reads.
///
/// ```
/// use rtm_lang::{Contexts, Parser, full_form};
///
/// let ctx = Contexts::default();
/// let mut parser = Parser::new("f[x, {1, 2}]\ng[\n  y]");
/// let first = parser.next_statement(&ctx).unwrap().unwrap();
/// assert_eq!(full_form(&first.expr, &ctx).to_string(), "f[x, List[1, 2]]");
/// let second = parser.next_statement(&ctx).unwrap().unwrap();
/// assert_eq!(full_form(&second.expr, &ctx).to_string(), "g[y]");
/// assert!(parser.next_statement(&ctx).is_none());
/// ```
#[derive(Debug)]
pub struct Parser<'s> {
    lexer: Lexer<'s>,
    src_len: usize,
    peeked: Option<Token<'s>>,
    /// End of the last token taken.
    last_end: usize,
    /// The brackets open around the current position, innermost last.
    open: Vec<(Unclosed, Span)>,
    /// Set after the end of the input or an error.
    done: bool,
}

impl<'s> Parser<'s> {
    /// A parser at the start of `src`.
    pub fn new(src: &'s str) -> Parser<'s> {
        Parser {
            lexer: Lexer::new(src),
            src_len: src.len(),
            peeked: None,
            last_end: 0,
            open: Vec::new(),
            done: false,
        }
    }

    /// The next statement, or `None` at the end of the input.
    ///
    /// After an error there is no way to tell where the next statement
    /// starts, so the parser stops: every later call returns `None`.
    pub fn next_statement(&mut self, ctx: &Contexts) -> Option<Result<Parsed, ParseError>> {
        if self.done {
            return None;
        }
        let result = self.statement(ctx).transpose();
        if !matches!(result, Some(Ok(_))) {
            self.done = true;
        }
        result
    }

    fn statement(&mut self, ctx: &Contexts) -> Result<Option<Parsed>, ParseError> {
        let first = self.peek()?;
        if first.kind == TokenKind::Eof {
            return Ok(None);
        }
        let start = first.span.start;
        let expr = self.expr(ctx)?;
        let next = self.peek()?;
        if next.kind != TokenKind::Eof && !next.newline_before {
            return Err(self.unexpected_next("the end of the statement"));
        }
        Ok(Some(Parsed {
            expr,
            span: Span::new(start, self.last_end),
        }))
    }

    // --- Tokens -------------------------------------------------------------

    fn peek(&mut self) -> Result<&Token<'s>, ParseError> {
        if self.peeked.is_none() {
            self.peeked = Some(self.lex()?);
        }
        Ok(self.peeked.as_ref().expect("just filled"))
    }

    fn bump(&mut self) -> Result<Token<'s>, ParseError> {
        let token = match self.peeked.take() {
            Some(token) => token,
            None => self.lex()?,
        };
        if token.kind != TokenKind::Eof {
            self.last_end = token.span.end;
        }
        Ok(token)
    }

    #[inline(never)]
    fn lex(&mut self) -> Result<Token<'s>, ParseError> {
        self.lexer.next_token()
    }

    /// The error for `token` standing where `expected` should be. The end
    /// of the input inside brackets means the input is incomplete.
    #[cold]
    #[inline(never)]
    fn unexpected(&self, token: &Token<'_>, expected: &'static str) -> ParseError {
        if token.kind == TokenKind::Eof
            && let Some(&(what, open)) = self.open.last()
        {
            return ParseError::new(
                ErrorKind::Incomplete(what),
                Span::new(open.start, self.src_len),
            );
        }
        let found = describe(&token.kind);
        ParseError::new(ErrorKind::Unexpected { found, expected }, token.span)
    }

    /// [`unexpected`](Self::unexpected) for the next token.
    fn unexpected_next(&mut self, expected: &'static str) -> ParseError {
        match self.peek() {
            Ok(token) => {
                let token = token.clone();
                self.unexpected(&token, expected)
            }
            Err(e) => e,
        }
    }

    // --- Expressions ----------------------------------------------------------

    // `expr` and `args` call each other once per bracket level, so their
    // stack frames decide how deep input can nest. They never hold a token:
    // everything that does is a separate function kept out of line
    // (`inline(never)`), which keeps both frames small.

    fn expr(&mut self, ctx: &Contexts) -> Result<Expr, ParseError> {
        let mut expr = match self.take_op(Op::LBrace)? {
            Some(open) => {
                let args = self.args(ctx, Op::RBrace, Unclosed::Brace, open)?;
                normal(Expr::symbol(system::List), args)
            }
            None => self.atom(ctx)?,
        };
        while let Some(open) = self.take_call()? {
            let args = self.args(ctx, Op::RBracket, Unclosed::Bracket, open)?;
            expr = normal(expr, args);
        }
        Ok(expr)
    }

    /// The arguments up to `close`, whose opening bracket was at `open`.
    fn args(
        &mut self,
        ctx: &Contexts,
        close: Op,
        what: Unclosed,
        open: Span,
    ) -> Result<Vec<Expr>, ParseError> {
        self.enter(what, open)?;
        let mut args = Vec::new();
        if self.take_op(close)?.is_none() {
            loop {
                let arg = if self.at_empty_arg(close)? {
                    Expr::symbol(system::Null)
                } else {
                    self.expr(ctx)?
                };
                args.push(arg);
                if !self.separator(close)? {
                    break;
                }
            }
        }
        self.open.pop();
        Ok(args)
    }

    /// Opens a bracket level, unless that goes beyond [`MAX_DEPTH`].
    #[inline(never)]
    fn enter(&mut self, what: Unclosed, open: Span) -> Result<(), ParseError> {
        if self.open.len() >= MAX_DEPTH {
            return Err(ParseError::new(ErrorKind::TooDeep, open));
        }
        self.open.push((what, open));
        Ok(())
    }

    /// Takes the next token if it is `op`, returning its span.
    #[inline(never)]
    fn take_op(&mut self, op: Op) -> Result<Option<Span>, ParseError> {
        if self.peek()?.kind == TokenKind::Op(op) {
            Ok(Some(self.bump()?.span))
        } else {
            Ok(None)
        }
    }

    /// Takes a `[` that applies the expression before it. Outside brackets,
    /// a `[` at the start of a line begins a new statement instead.
    #[inline(never)]
    fn take_call(&mut self) -> Result<Option<Span>, ParseError> {
        let at_top = self.open.is_empty();
        let next = self.peek()?;
        if next.kind != TokenKind::Op(Op::LBracket) || (at_top && next.newline_before) {
            return Ok(None);
        }
        Ok(Some(self.bump()?.span))
    }

    /// Whether the next argument is empty: `f[a,]`, `f[,a]`.
    #[inline(never)]
    fn at_empty_arg(&mut self, close: Op) -> Result<bool, ParseError> {
        let kind = &self.peek()?.kind;
        Ok(*kind == TokenKind::Op(Op::Comma) || *kind == TokenKind::Op(close))
    }

    /// Takes the `,` (true) or the `close` bracket (false) after an
    /// argument.
    #[inline(never)]
    fn separator(&mut self, close: Op) -> Result<bool, ParseError> {
        let token = self.bump()?;
        match token.kind {
            TokenKind::Op(Op::Comma) => Ok(true),
            TokenKind::Op(op) if op == close => Ok(false),
            _ => {
                let expected = if close == Op::RBracket {
                    "`,` or `]`"
                } else {
                    "`,` or `}`"
                };
                Err(self.unexpected(&token, expected))
            }
        }
    }

    /// An expression made of one token, or a negative number.
    #[inline(never)]
    fn atom(&mut self, ctx: &Contexts) -> Result<Expr, ParseError> {
        let token = self.bump()?;
        Ok(match token.kind {
            TokenKind::Symbol(name) => {
                let id = ctx
                    .resolve(&name)
                    .map_err(|e| ParseError::new(ErrorKind::Symbol(e), token.span))?;
                Expr::symbol(id)
            }
            TokenKind::Number(n) => Expr::number(n),
            TokenKind::String(s) => Expr::string(s),
            TokenKind::Op(Op::Minus) if matches!(self.peek()?.kind, TokenKind::Number(_)) => {
                let TokenKind::Number(n) = self.bump()?.kind else {
                    unreachable!("peeked a number")
                };
                Expr::number(-n)
            }
            _ => return Err(self.unexpected(&token, "an expression")),
        })
    }
}

/// `head[args]`, out of line (see `Parser::expr`).
#[inline(never)]
fn normal(head: Expr, args: Vec<Expr>) -> Expr {
    Expr::normal(head, args)
}

/// A token as messages name it.
fn describe(kind: &TokenKind<'_>) -> Box<str> {
    match kind {
        TokenKind::Symbol(name) => format!("`{name}`").into(),
        TokenKind::Number(_) => "a number".into(),
        TokenKind::String(_) => "a string".into(),
        TokenKind::Blank(_) => "a pattern".into(),
        TokenKind::Slot(_) | TokenKind::SlotSequence(_) => "a slot `#`".into(),
        TokenKind::Out(_) => "`%`".into(),
        TokenKind::Op(op) => format!("`{}`", op.as_str()).into(),
        TokenKind::Eof => "the end of the input".into(),
    }
}

/// Reads `src` as exactly one statement.
///
/// ```
/// use rtm_lang::{Contexts, full_form, parse};
///
/// let ctx = Contexts::default();
/// let expr = parse("Plus[x, Times[-1, y]]", &ctx).unwrap();
/// assert_eq!(full_form(&expr, &ctx).to_string(), "Plus[x, Times[-1, y]]");
/// assert!(parse("f[x", &ctx).unwrap_err().is_incomplete());
/// ```
///
/// # Errors
///
/// The first error, or an error if `src` holds no statement or more than
/// one.
pub fn parse(src: &str, ctx: &Contexts) -> Result<Expr, ParseError> {
    let mut parser = Parser::new(src);
    let Some(first) = parser.next_statement(ctx) else {
        let kind = ErrorKind::Unexpected {
            found: "the end of the input".into(),
            expected: "an expression",
        };
        return Err(ParseError::new(kind, Span::new(src.len(), src.len())));
    };
    let first = first?;
    match parser.next_statement(ctx) {
        None => Ok(first.expr),
        Some(Err(e)) => Err(e),
        Some(Ok(second)) => {
            let kind = ErrorKind::Unexpected {
                found: "a second statement".into(),
                expected: "the end of the input",
            };
            Err(ParseError::new(kind, second.span))
        }
    }
}
