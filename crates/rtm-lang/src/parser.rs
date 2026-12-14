// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The parser: tokens to expressions.
//!
//! A precedence (Pratt) parser driven by the operator table in `ops`. It
//! reads `FullForm` (symbols, numbers, strings, `h[args]`, `{args}`),
//! parentheses and every plain-text operator: arithmetic, comparison and
//! logic, patterns (`x_h`, `x:p`, `p:d`, `p?f`, `p /; c`, `p..`, `a|b`),
//! rules, assignments, pure functions (`#`, `&`, `|->`), `%`, the `@`,
//! `//`, `/@`, `@@`, `@@@`, `@*`, `/*` forms, parts and spans (`e[[i]]`,
//! `a;;b`), `;`, `::`, `'`, `~f~`, `++`, `--`, `<->`, `<<`, `>>`, `>>>`,
//! `∈` and `∂_x` (RFC 0002, "Parser implementation"). The crate
//! documentation sums up what users see; this is the detail.
//!
//! Rules taken from Mathematica (checked 2026-12-09):
//!
//! - An empty argument is `Null`, with a warning: `f[a,]` is
//!   `f[a, Null]` and `{,}` is `{Null, Null}`.
//! - A line break ends a statement when the expression is complete and no
//!   bracket is open: `a` ⏎ `+ b` is two statements, `a +` ⏎ `b` is one,
//!   and inside brackets line breaks are spaces.
//! - Parentheses keep their grouping: `(a + b) + c` is
//!   `Plus[Plus[a, b], c]`.
//! - `a / b` is `Times[a, Power[b, -1]]`, grouped to the left, and binds
//!   more tightly than `*`: `a b / c` is `Times[a, Times[b, Power[c, -1]]]`.
//! - A run of comparisons is one expression: `a < b < c` is
//!   `Less[a, b, c]`, `a < b <= c` is `Inequality[a, Less, b, LessEqual, c]`.
//! - A prefix `+` gives `Plus[x]` except as a term of a sum: `+a b` is
//!   `Times[Plus[a], b]`, `a + +b` is `Plus[a, b]`.
//! - `sym:p` belongs to the symbol, whatever stands before it
//!   (`a + x:b` is `Plus[a, Pattern[x, b]]`); a `:` inside `p` ends `p` and
//!   gives the default (`x:a + y:b` is `Optional[Pattern[x, Plus[a, y]], b]`).
//! - `p?f` takes a single atom or bracketed expression as `f`
//!   (`x_?f[#]` is `PatternTest[x_, f][#]`), and `p?f?g` is an error.
//! - A part of `;;` or `;` left out is `All` (1 before the first `;;`) or
//!   `Null`: `a;;` is `Span[a, All]`, `;;b` is `Span[1, b]`, `a;` is
//!   `CompoundExpression[a, Null]`. A `;;` after a complete span starts
//!   another one, multiplied in: `a;;b;;` is
//!   `Times[Span[a, b], Span[1, All]]`. A line break after `a;` or `a;;`
//!   ends the statement.
//! - `e[[i]]` binds like a call; an empty part (`a[[1,]]`) is an error.
//! - `f'` is postfix and binds more tightly than `!` but less tightly than
//!   `@`, `/@` and `~f~`: `f@x'` is `Derivative[1][f[x]]`.
//! - After `<<`, `>>` and `>>>` a file name is read as written, up to a
//!   space, `;`, `,` or closing bracket: `<<a/b.m` is `Get["a/b.m"]`.
//!   `x >> a >> b` is an error.
//!
//! Mathematica reads `a[ [1] ]` (a space between the brackets) as a part;
//! RT-Math reads `[[` only as one token, so this is an error. `∂_x f`
//! (`D[f, x]`) is RT-Math's plain text for Mathematica's 2D `∂` with a
//! subscript (RFC 0002, deviation 14).
//!
//! A minus sign follows deviation 12 of RFC 0002 instead, the same way
//! before every term: `-2` is a number, `a - 2 b` is
//! `Plus[a, Times[-2, b]]`, `-a b` is `Times[-1, a, b]`, and the sign never
//! goes into a power or through parentheses (`-2^2`, `-(2)`).
//!
//! Mathematica rejects a prefix operator right after `.` (`a.-b`); RT-Math
//! reads it like after any other operator: `Dot[a, Times[-1, b]]`.
//!
//! Inside brackets, factors on different lines read as a product, as in
//! Mathematica, but with a warning: `(a` ⏎ `b)` is `a*b` (deviation 6).

use std::borrow::Cow;
use std::collections::HashMap;

use rtm_core::{Expr, SymbolId, system};

use crate::context::Contexts;
use crate::error::{ErrorKind, ParseError, Unclosed};
use crate::lexer::{BlankKind, Lexer, Op, OutArg, SlotArg, Token, TokenKind};
use crate::ops::{self, Form, OpInfo};
use crate::span::{Span, Spans};
use crate::warning::{Warning, WarningKind};

#[cfg(test)]
mod tests;

/// The deepest nesting the parser accepts: brackets, parentheses and
/// operators whose operand is itself an operator expression (`-(-(-x))`,
/// `a^b^c`) each count as a level, while runs such as `a + b + c` or
/// `f[a][b]` do not. The parser is recursive; deeper input is an error
/// rather than a stack overflow.
///
/// The limit reads anything Mathematica's own parser reads, which stops at
/// a limit of its own (checked 2026-12-10): it takes 510 levels here, for
/// 509 nested parentheses or a Horner form `a + b*(a + b*(...))` 169 deep.
/// And it fits a 2 MiB thread stack (Rust's default for new threads) in a
/// debug build with a fifth of it to spare: the costliest shape, a chain
/// such as `a -> a -> ...`, takes about 3.2 KiB per level there, and about
/// 0.7 KiB in a release build.
pub const MAX_DEPTH: usize = 512;

/// A statement read from the source: one top-level expression.
#[derive(Debug, Clone)]
pub struct Parsed {
    /// The expression.
    pub expr: Expr,
    /// Where it is in the source.
    pub span: Span,
    /// What it says that it probably does not mean, in the order found.
    /// Almost always empty.
    pub warnings: Vec<Warning>,
    /// Where each node was written, if the parser was made
    /// [`with_spans`](Parser::with_spans); otherwise empty.
    pub spans: Spans,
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
pub struct Parser<'s>(Mode<'s>);

/// A parser compiled twice, so that one that records no spans spends no
/// time on them: the choice is made once per statement, not at each node.
#[derive(Debug)]
enum Mode<'s> {
    Plain(Reader<'s, false>),
    Spans(Reader<'s, true>),
}

impl<'s> Parser<'s> {
    /// A parser at the start of `src`.
    pub fn new(src: &'s str) -> Parser<'s> {
        Parser(Mode::Plain(Reader::new(src)))
    }

    /// The same parser, recording where each node of a statement was
    /// written ([`Parsed::spans`]). Reading takes about half as long again
    /// (see `benches/parse.rs`), so a tool asks for spans only when it
    /// shows them, as the evaluator's messages do; one that does not ask
    /// pays nothing for them.
    pub fn with_spans(self) -> Parser<'s> {
        match self.0 {
            Mode::Plain(reader) => Parser(Mode::Spans(reader.with_spans())),
            spans @ Mode::Spans(_) => Parser(spans),
        }
    }

    /// The next statement, or `None` at the end of the input.
    ///
    /// After an error there is no way to tell where the next statement
    /// starts, so the parser stops: every later call returns `None`.
    pub fn next_statement(&mut self, ctx: &Contexts) -> Option<Result<Parsed, ParseError>> {
        match &mut self.0 {
            Mode::Plain(reader) => reader.next_statement(ctx),
            Mode::Spans(reader) => reader.next_statement(ctx),
        }
    }

    /// Whether no statement is left: only white space and comments remain,
    /// or the parser stopped after an error. Then
    /// [`next_statement`](Parser::next_statement) returns `None`.
    ///
    /// It looks at the next token only, so it does not depend on the
    /// [`Contexts`]: a REPL can ask it before evaluating the statement just
    /// read, to show that statement's result as the last one.
    ///
    /// ```
    /// use rtm_lang::{Contexts, Parser};
    ///
    /// let ctx = Contexts::default();
    /// let mut parser = Parser::new("a\nb (* done *)\n");
    /// parser.next_statement(&ctx);
    /// assert!(!parser.at_end());
    /// parser.next_statement(&ctx);
    /// assert!(parser.at_end());
    /// ```
    pub fn at_end(&mut self) -> bool {
        match &mut self.0 {
            Mode::Plain(reader) => reader.at_end(),
            Mode::Spans(reader) => reader.at_end(),
        }
    }
}

/// The parser, recording spans if `SPANS`.
#[derive(Debug)]
struct Reader<'s, const SPANS: bool> {
    lexer: Lexer<'s>,
    src_len: usize,
    peeked: Option<Token<'s>>,
    /// The token after `peeked`, when `;;` needed to look that far.
    peeked2: Option<Token<'s>>,
    /// Start and end of the last token taken.
    last: Span,
    /// The brackets open around the current position, innermost last.
    open: Vec<(Unclosed, Span)>,
    /// How many operands are being read inside each other.
    depth: usize,
    /// Reading the `p` of `sym:p`, where a `:` ends `p` (see
    /// [`Reader::pattern`]).
    in_pattern: bool,
    /// The warnings of the statement being read.
    warnings: Vec<Warning>,
    /// The symbols the names in the statement being read stand for. A
    /// statement is read with one [`Contexts`], so a name means the same
    /// symbol throughout it; looking it up here is several times cheaper
    /// than resolving it again (see `benches/parse.rs`).
    names: HashMap<Cow<'s, str>, SymbolId>,
    /// The spans of the statement being read, if `SPANS`.
    spans: Spans,
    /// If `SPANS`: where each operand being read starts,
    /// innermost last. Kept here rather than in the recursion's frames,
    /// whose size decides how deep input can nest.
    starts: Vec<usize>,
    /// If `SPANS`: the span of each term with a pending sign,
    /// by the address of its operand's node. The span may end after the
    /// operand's, as in `-(x)`. Kept here rather than in [`Term`], whose
    /// size counts for the same reason.
    signed: Vec<(usize, Span)>,
    /// Set after the end of the input or an error.
    done: bool,
}

impl<'s, const SPANS: bool> Reader<'s, SPANS> {
    fn new(src: &'s str) -> Reader<'s, SPANS> {
        Reader {
            lexer: Lexer::new(src),
            src_len: src.len(),
            peeked: None,
            peeked2: None,
            last: Span::new(0, 0),
            open: Vec::new(),
            depth: 0,
            in_pattern: false,
            warnings: Vec::new(),
            names: HashMap::new(),
            spans: Spans::default(),
            starts: Vec::new(),
            signed: Vec::new(),
            done: false,
        }
    }

    /// The same reader, recording spans.
    fn with_spans(self) -> Reader<'s, true> {
        Reader {
            lexer: self.lexer,
            src_len: self.src_len,
            peeked: self.peeked,
            peeked2: self.peeked2,
            last: self.last,
            open: self.open,
            depth: self.depth,
            in_pattern: self.in_pattern,
            warnings: self.warnings,
            names: self.names,
            spans: Spans::default(),
            starts: Vec::new(),
            signed: Vec::new(),
            done: self.done,
        }
    }

    fn next_statement(&mut self, ctx: &Contexts) -> Option<Result<Parsed, ParseError>> {
        if self.done {
            return None;
        }
        let result = self.statement(ctx).transpose();
        if !matches!(result, Some(Ok(_))) {
            self.done = true;
        }
        result
    }

    fn at_end(&mut self) -> bool {
        self.done || matches!(self.peek(), Ok(token) if token.kind == TokenKind::Eof)
    }

    fn statement(&mut self, ctx: &Contexts) -> Result<Option<Parsed>, ParseError> {
        let first = self.peek()?;
        if first.kind == TokenKind::Eof {
            return Ok(None);
        }
        let start = first.span.start;
        self.names.clear();
        self.starts.clear();
        self.signed.clear();
        let expr = self.expr(ctx)?;
        let next = self.peek()?;
        if next.kind != TokenKind::Eof && !next.newline_before {
            return Err(self.unexpected_next("the end of the statement"));
        }
        Ok(Some(Parsed {
            expr,
            span: Span::new(start, self.last.end),
            warnings: std::mem::take(&mut self.warnings),
            spans: std::mem::take(&mut self.spans),
        }))
    }

    // --- Spans ----------------------------------------------------------------

    /// Where the operand whose prefix was just read starts, or [`NO_SPAN`]
    /// when spans are not recorded.
    #[inline(always)]
    fn operand_start(&mut self) -> usize {
        if !SPANS {
            return NO_SPAN;
        }
        self.starts.pop().unwrap_or(NO_SPAN)
    }

    /// Records the span of `term`, an operand from `start` to the last token
    /// taken. A term with a pending sign is not a node yet: its span is kept
    /// for [`Term::settle`].
    #[inline(always)]
    fn note(&mut self, term: &Term, start: usize) {
        if start != NO_SPAN {
            self.note_span(term, Span::new(start, self.last.end));
        }
    }

    #[inline(never)]
    fn note_span(&mut self, term: &Term, span: Span) {
        if term.sign == Sign::None {
            self.record(&term.expr, span);
        } else {
            self.signed.push((term.expr.as_ptr() as usize, span));
        }
    }

    /// Gives `node` the span `span` if spans are recorded and it has none
    /// yet (see [`Spans::record`]).
    #[inline(never)]
    fn record(&mut self, node: &Expr, span: Span) {
        if SPANS {
            self.spans.record(node, span);
        }
    }

    // --- Tokens -------------------------------------------------------------

    fn peek(&mut self) -> Result<&Token<'s>, ParseError> {
        if self.peeked.is_none() {
            self.peeked = Some(match self.peeked2.take() {
                Some(token) => token,
                None => self.lex()?,
            });
        }
        Ok(self.peeked.as_ref().expect("just filled"))
    }

    /// The token after the next one.
    #[inline(never)]
    fn peek2(&mut self) -> Result<&Token<'s>, ParseError> {
        self.peek()?;
        if self.peeked2.is_none() {
            self.peeked2 = Some(self.lex()?);
        }
        Ok(self.peeked2.as_ref().expect("just filled"))
    }

    fn bump(&mut self) -> Result<Token<'s>, ParseError> {
        let token = match self.peeked.take() {
            Some(token) => token,
            None => match self.peeked2.take() {
                Some(token) => token,
                None => self.lex()?,
            },
        };
        if token.kind != TokenKind::Eof {
            self.last = token.span;
        }
        Ok(token)
    }

    #[inline(never)]
    fn lex(&mut self) -> Result<Token<'s>, ParseError> {
        self.lexer.next_token()
    }

    /// The error for `token` standing where `expected` should be. The end
    /// of the input inside brackets or after an operator means the input is
    /// incomplete.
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
        if token.kind == TokenKind::Eof {
            // An operator still waiting for what follows it: `a +`, `f /: g`.
            let span = Span::new(self.last.start, self.src_len);
            return ParseError::new(ErrorKind::Incomplete(Unclosed::Operator), span);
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

    // `operand`, `prefix`, `infix` and the functions they call recurse once
    // per level of nesting, so their stack frames decide how deep input can
    // nest. They hold no token: everything that does is a separate function
    // kept out of line (`inline(never)`), which keeps the frames small.

    /// A whole expression, as inside brackets.
    fn expr(&mut self, ctx: &Contexts) -> Result<Expr, ParseError> {
        Ok(self.operand(ctx, 0)?.settle(self))
    }

    /// An expression made of operators that bind more tightly than `min`.
    /// A sign in front may still be pending (see [`Term`]).
    fn operand(&mut self, ctx: &Contexts, min: u16) -> Result<Term, ParseError> {
        self.descend()?;
        let first = self.prefix(ctx)?;
        let start = self.operand_start();
        self.note(&first, start);
        let term = self.infixes(ctx, first, min, start)?;
        self.depth -= 1;
        Ok(term)
    }

    /// Applies the operators after `left`, which starts at `start` (or has
    /// no span: [`NO_SPAN`]), that bind more tightly than `min`.
    fn infixes(
        &mut self,
        ctx: &Contexts,
        mut left: Term,
        min: u16,
        start: usize,
    ) -> Result<Term, ParseError> {
        while let Some(next) = self.next_infix(min)? {
            left = match next {
                Infix::Call(open) => self.call(ctx, left, open)?,
                Infix::Part(open) => self.part(ctx, left, open)?,
                Infix::Product => self.product(ctx, left)?,
                Infix::Op(info) => self.operator(ctx, info, left)?,
            };
            self.note(&left, start);
        }
        Ok(left)
    }

    /// An atom, a bracketed expression or a prefix operator with its operand.
    fn prefix(&mut self, ctx: &Contexts) -> Result<Term, ParseError> {
        Ok(match self.prefix_token(ctx)? {
            Prefix::Atom(atom) => atom,
            Prefix::Paren(open) => self.paren(ctx, open)?,
            Prefix::Brace(open) => {
                let args = self.args(ctx, Op::RBrace, Unclosed::Brace, open)?;
                Term::new(normal(Expr::symbol(system::List), args))
            }
            // `<|a -> 1|>` reads as the normal expression `Association[a ->
            // 1]`, as in Mathematica; evaluating it makes the association.
            Prefix::Association(open) => {
                let args = self.args(ctx, Op::RAssoc, Unclosed::Association, open)?;
                Term::new(normal(Expr::symbol(system::Association), args))
            }
            Prefix::Sign(sign) => self.operand(ctx, ops::SIGN)?.signed(self, sign),
            Prefix::Not(times) => self.not(ctx, times)?,
            Prefix::Pattern(name) => self.pattern(ctx, name)?,
            Prefix::Pre(head) => {
                let operand = self.operand(ctx, ops::INCREMENT - 1)?.settle(self);
                Term::new(normal(Expr::symbol(head), vec![operand]))
            }
            Prefix::Span => Term::new(self.span(ctx, Expr::from(1))?),
            Prefix::PartialD => self.partial_d(ctx)?,
            Prefix::Optional(blank) => self.optional(ctx, blank)?,
        })
    }

    /// `sym:p`, after the `:`, with `:d` after it if there is one:
    /// `Pattern[sym, p]`, `Optional[Pattern[sym, p], d]`.
    ///
    /// As in Mathematica, `sym:` belongs to the symbol whatever stands
    /// before it (`a + x:b` is `Plus[a, Pattern[x, b]]`), and inside `p`
    /// a `:` outside brackets ends `p` and gives the default instead
    /// (`x:a + y:b` is `Optional[Pattern[x, Plus[a, y]], b]`).
    fn pattern(&mut self, ctx: &Contexts, name: Expr) -> Result<Term, ParseError> {
        let outer = std::mem::replace(&mut self.in_pattern, true);
        let pattern = self.operand(ctx, ops::PATTERN)?.settle(self);
        self.in_pattern = outer;
        let pattern = normal(Expr::symbol(system::Pattern), vec![name, pattern]);
        if self.take_colon()? {
            return self.optional(ctx, pattern);
        }
        Ok(Term::new(pattern))
    }

    /// `p:d` after the `:`: `Optional[p, d]`.
    fn optional(&mut self, ctx: &Contexts, pattern: Expr) -> Result<Term, ParseError> {
        // Never inside the `p` of a `sym:p`, where `:` starts nothing.
        debug_assert!(!self.in_pattern);
        let default = self.operand(ctx, ops::OPTIONAL)?.settle(self);
        Ok(Term::new(normal(
            Expr::symbol(system::Optional),
            vec![pattern, default],
        )))
    }

    /// `(expr)`.
    fn paren(&mut self, ctx: &Contexts, open: Span) -> Result<Term, ParseError> {
        self.open.push((Unclosed::Paren, open));
        let outer = std::mem::replace(&mut self.in_pattern, false);
        let expr = self.expr(ctx)?;
        self.in_pattern = outer;
        self.close(Op::RParen, "`)`")?;
        self.open.pop();
        Ok(Term::new(expr))
    }

    /// `!x`, or `!!x` when `times` is 2.
    fn not(&mut self, ctx: &Contexts, times: u8) -> Result<Term, ParseError> {
        let info = ops::prefix(Op::Bang).expect("in the table");
        let mut expr = self.operand(ctx, info.power)?.settle(self);
        for _ in 0..times {
            expr = normal(Expr::symbol(info.head), vec![expr]);
        }
        Ok(Term::new(expr))
    }

    /// `left[args]`, after the `[` at `open`.
    fn call(&mut self, ctx: &Contexts, left: Term, open: Span) -> Result<Term, ParseError> {
        let args = self.args(ctx, Op::RBracket, Unclosed::Bracket, open)?;
        Ok(Term::new(normal(left.settle(self), args)))
    }

    /// Applies the operator `info`, or a run of it, to `left`. The
    /// operator is not taken yet.
    fn operator(&mut self, ctx: &Contexts, info: &OpInfo, left: Term) -> Result<Term, ParseError> {
        let expr = match (info.form, info.op) {
            (_, Op::Question) => self.test(ctx, left)?,
            (_, Op::SlashColon) => self.tag(ctx, left)?,
            (_, Op::ColonColon) => self.message_name(info, left)?,
            (_, Op::Quote) => self.derivative(left)?,
            (_, Op::Tilde) => self.infix_call(ctx, info, left)?,
            (_, Op::SemiSemi) => {
                self.skip()?;
                let first = left.settle(self);
                self.span(ctx, first)?
            }
            (_, Op::GreaterGreater | Op::GreaterGreaterGreater) => self.put(info, left)?,
            (_, Op::Semi) => self.compound(ctx, info, left)?,
            (Form::Postfix, _) => {
                self.skip()?;
                normal(Expr::symbol(info.head), vec![left.settle(self)])
            }
            (Form::Right, _) => self.right(ctx, info, left)?,
            (Form::Left, Op::Slash) => self.quotient(ctx, info, left)?,
            (Form::Left, _) => self.left(ctx, info, left)?,
            (Form::Flat, Op::Plus | Op::Minus) => self.sum(ctx, left)?,
            (Form::Chain, _) => self.chain(ctx, left)?,
            _ => self.run(ctx, info, left)?,
        };
        Ok(Term::new(expr))
    }

    /// An operator that groups to the right: `head[a, b]`, or `a[b]` for
    /// `a @ b`.
    fn right(&mut self, ctx: &Contexts, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        self.skip()?;
        let right = self.operand(ctx, info.power - 1)?.settle(self);
        Ok(if info.op == Op::At {
            normal(left.settle(self), vec![right])
        } else {
            normal(Expr::symbol(info.head), vec![left.settle(self), right])
        })
    }

    /// An operator that groups to the left: `head[a, b]`, or `b[a]` for
    /// `a // b`.
    fn left(&mut self, ctx: &Contexts, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        self.skip()?;
        let right = self.operand(ctx, info.power)?.settle(self);
        Ok(if info.op == Op::SlashSlash {
            normal(right, vec![left.settle(self)])
        } else {
            normal(Expr::symbol(info.head), vec![left.settle(self), right])
        })
    }

    /// `p ? f`: `PatternTest[p, f]`, where `f` is an atom or a bracketed
    /// expression. As in Mathematica, `p?f?g` is an error.
    fn test(&mut self, ctx: &Contexts, left: Term) -> Result<Expr, ParseError> {
        self.skip()?;
        let test = self.operand(ctx, ops::CALL)?.settle(self);
        if self.next_op()? == Some(Op::Question) {
            return Err(self.unexpected_next("an operator other than a second `?`"));
        }
        let head = Expr::symbol(system::PatternTest);
        Ok(normal(head, vec![left.settle(self), test]))
    }

    /// `f /: lhs = rhs` after `f`: `TagSet[f, lhs, rhs]`, and likewise
    /// `TagSetDelayed` for `:=` and `TagUnset[f, lhs]` for `=.`.
    fn tag(&mut self, ctx: &Contexts, left: Term) -> Result<Expr, ParseError> {
        self.skip()?;
        let lhs = self.operand(ctx, ops::SET)?.settle(self);
        let (head, has_rhs) = self.tag_assignment()?;
        let mut args = vec![left.settle(self), lhs];
        if has_rhs {
            args.push(self.operand(ctx, ops::SET - 1)?.settle(self));
        }
        Ok(normal(Expr::symbol(head), args))
    }

    /// `e[[i, j]]` after the `[[` at `open`: `Part[e, i, j]`. Unlike in
    /// `f[...]`, an empty part is an error, as in Mathematica.
    fn part(&mut self, ctx: &Contexts, left: Term, open: Span) -> Result<Term, ParseError> {
        self.open.push((Unclosed::Part, open));
        let outer = std::mem::replace(&mut self.in_pattern, false);
        let mut args = vec![left.settle(self)];
        if self.take_op(Op::RBracket)?.is_none() {
            loop {
                args.push(self.expr(ctx)?);
                if !self.separator(Op::RBracket)? {
                    break;
                }
            }
        }
        self.close(Op::RBracket, "a second `]`")?;
        self.in_pattern = outer;
        self.open.pop();
        Ok(Term::new(normal(Expr::symbol(system::Part), args)))
    }

    /// `a ;; b ;; c` after the first `;;`, where `first` is `a` (or 1).
    /// As in Mathematica, a `;;` right after a complete span starts another
    /// one, multiplied: `a;;b;;` is `Times[Span[a, b], Span[1, All]]`.
    fn span(&mut self, ctx: &Contexts, first: Expr) -> Result<Expr, ParseError> {
        let span = self.span_parts(ctx, first)?;
        if self.next_op()? != Some(Op::SemiSemi) {
            return Ok(span);
        }
        let mut factors = vec![span];
        while self.next_op()? == Some(Op::SemiSemi) {
            self.skip()?;
            factors.push(self.span_parts(ctx, Expr::from(1))?);
        }
        Ok(normal(Expr::symbol(system::Times), factors))
    }

    /// The second and third parts of a span. A part left out is `All`;
    /// the third needs its own `;;` and an operand after it.
    fn span_parts(&mut self, ctx: &Contexts, first: Expr) -> Result<Expr, ParseError> {
        let mut parts = vec![first];
        parts.push(if self.starts_span_part()? {
            self.operand(ctx, ops::SPAN)?.settle(self)
        } else {
            Expr::symbol(system::All)
        });
        if self.take_third_span_part()? {
            parts.push(self.operand(ctx, ops::SPAN)?.settle(self));
        }
        Ok(normal(Expr::symbol(system::Span), parts))
    }

    /// `a; b; c`: `CompoundExpression[a, b, c]`, with `Null` for a part
    /// left out (`a;` is `CompoundExpression[a, Null]`).
    fn compound(&mut self, ctx: &Contexts, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        let mut args = vec![left.settle(self)];
        while self.take_same_run(info)? {
            args.push(if self.starts_next_expression()? {
                self.operand(ctx, info.power)?.settle(self)
            } else {
                Expr::symbol(system::Null)
            });
        }
        Ok(normal(Expr::symbol(info.head), args))
    }

    /// `f::tag::lang`: `MessageName[f, "tag", "lang"]`.
    fn message_name(&mut self, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        let mut args = vec![left.settle(self)];
        while self.take_same_run(info)? {
            args.push(self.message_tag()?);
        }
        Ok(normal(Expr::symbol(info.head), args))
    }

    /// `f'''`: `Derivative[3][f]`. Spaces may separate the quotes.
    fn derivative(&mut self, left: Term) -> Result<Expr, ParseError> {
        let mut order: i64 = 0;
        while self.next_op()? == Some(Op::Quote) {
            self.skip()?;
            order += 1;
        }
        let head = normal(Expr::symbol(system::Derivative), vec![Expr::from(order)]);
        Ok(normal(head, vec![left.settle(self)]))
    }

    /// `a ~f~ b`: `f[a, b]`.
    fn infix_call(
        &mut self,
        ctx: &Contexts,
        info: &OpInfo,
        left: Term,
    ) -> Result<Expr, ParseError> {
        self.skip()?;
        let f = self.operand(ctx, info.power)?.settle(self);
        self.close(Op::Tilde, "`~`")?;
        let right = self.operand(ctx, info.power)?.settle(self);
        Ok(normal(f, vec![left.settle(self), right]))
    }

    /// `x >> file` and `x >>> file`: `Put[x, "file"]`, `PutAppend[x,
    /// "file"]`. As in Mathematica, they do not chain.
    fn put(&mut self, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        self.skip()?;
        let file = self.file_name()?;
        if matches!(
            self.next_op()?,
            Some(Op::GreaterGreater | Op::GreaterGreaterGreater)
        ) {
            return Err(self.unexpected_next("the end of the `>>`"));
        }
        Ok(normal(
            Expr::symbol(info.head),
            vec![left.settle(self), file],
        ))
    }

    /// `∂_x f` and `∂_{x, y} f` after the `∂`: `D[f, x]`, `D[f, x, y]`.
    /// This is RT-Math's plain text for Mathematica's 2D `∂` with a
    /// subscript; the braces stand for the subscript box, so `∂_{{x, 2}} f`
    /// is `D[f, {x, 2}]`, as there.
    fn partial_d(&mut self, ctx: &Contexts) -> Result<Term, ParseError> {
        let mut args = vec![Expr::symbol(system::Null)];
        match self.subscript(ctx)? {
            Subscript::Name(x) => args.push(x),
            Subscript::Brace(open) => {
                args.extend(self.args(ctx, Op::RBrace, Unclosed::Brace, open)?);
                if args.len() == 1 {
                    let kind = ErrorKind::Unexpected {
                        found: "`}`".into(),
                        expected: "a variable",
                    };
                    return Err(ParseError::new(kind, self.last));
                }
            }
        }
        args[0] = self.operand(ctx, ops::PARTIAL_D)?.settle(self);
        Ok(Term::new(normal(Expr::symbol(system::D), args)))
    }

    /// `a / b`: `Times[a, Power[b, -1]]`.
    fn quotient(&mut self, ctx: &Contexts, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        self.skip()?;
        let right = self.operand(ctx, info.power)?.settle(self);
        let mut args = Vec::with_capacity(3);
        left.push_factor(self, &mut args);
        args.push(normal(
            Expr::symbol(system::Power),
            vec![right, Expr::from(-1)],
        ));
        Ok(normal(Expr::symbol(system::Times), args))
    }

    /// `a . b . c` and other `Flat` operators.
    fn run(&mut self, ctx: &Contexts, info: &OpInfo, left: Term) -> Result<Expr, ParseError> {
        let mut args = vec![left.settle(self)];
        while self.take_same_run(info)? {
            args.push(self.operand(ctx, info.power)?.settle(self));
        }
        Ok(normal(Expr::symbol(info.head), args))
    }

    /// `a b c` or `a * b * c`, starting with `left`.
    fn product(&mut self, ctx: &Contexts, left: Term) -> Result<Term, ParseError> {
        let mut args = Vec::with_capacity(2);
        left.push_factor(self, &mut args);
        while self.take_factor()? {
            args.push(self.operand(ctx, ops::TIMES)?.settle(self));
        }
        Ok(Term::new(normal(Expr::symbol(system::Times), args)))
    }

    /// `a + b - c`, starting with `left`.
    fn sum(&mut self, ctx: &Contexts, left: Term) -> Result<Expr, ParseError> {
        let mut args = vec![left.term_of_sum(self)];
        while let Some(op) = self.take_sum_op()? {
            let term = if op == Op::Plus {
                self.operand(ctx, ops::PLUS)?
            } else {
                // `a - x ...` reads as `a + (-x ...)`: the sign goes to the
                // first factor, as for a prefix minus (deviation 12).
                // The minus is the sum's, so `Times[-1, x ...]` is not
                // written and has no span.
                let first = self.operand(ctx, ops::SIGN)?.signed(self, Sign::Minus);
                self.infixes(ctx, first, ops::PLUS, NO_SPAN)?
            };
            args.push(term.term_of_sum(self));
        }
        Ok(normal(Expr::symbol(system::Plus), args))
    }

    /// `a < b <= c`, starting with `left`.
    fn chain(&mut self, ctx: &Contexts, left: Term) -> Result<Expr, ParseError> {
        let mut operands = vec![left.settle(self)];
        let mut heads: Vec<SymbolId> = Vec::new();
        while let Some(head) = self.take_comparison()? {
            heads.push(head);
            operands.push(self.operand(ctx, ops::COMPARE)?.settle(self));
        }
        Ok(comparison(heads, operands))
    }

    /// The arguments up to `close`, whose opening bracket was at `open`.
    fn args(
        &mut self,
        ctx: &Contexts,
        close: Op,
        what: Unclosed,
        open: Span,
    ) -> Result<Vec<Expr>, ParseError> {
        self.open.push((what, open));
        let outer = std::mem::replace(&mut self.in_pattern, false);
        let mut args = Vec::new();
        if self.take_op(close)?.is_none() {
            loop {
                let arg = if self.at_empty_arg(close)? {
                    self.warn_here(WarningKind::EmptyArgument)?;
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
        self.in_pattern = outer;
        self.open.pop();
        Ok(args)
    }

    /// Goes one level deeper, unless that goes beyond [`MAX_DEPTH`].
    #[inline(never)]
    fn descend(&mut self) -> Result<(), ParseError> {
        if self.depth > MAX_DEPTH {
            let span = self.peek()?.span;
            return Err(ParseError::new(ErrorKind::TooDeep, span));
        }
        self.depth += 1;
        Ok(())
    }

    /// The next token as an operator that continues the expression, if it
    /// binds more tightly than `min`. Outside brackets, a token at the start
    /// of a line begins a new statement instead.
    #[inline(never)]
    fn next_infix(&mut self, min: u16) -> Result<Option<Infix>, ParseError> {
        let at_top = self.open.is_empty();
        let next = self.peek()?;
        if at_top && next.newline_before {
            return Ok(None);
        }
        let (infix, power) = match next.kind {
            TokenKind::Op(Op::LBracket) => (Infix::Call(next.span), ops::CALL),
            TokenKind::Op(Op::LPart) => (Infix::Part(next.span), ops::CALL),
            TokenKind::Op(op) => match ops::infix(op) {
                Some(info) if info.head == system::Times && info.form == Form::Flat => {
                    (Infix::Product, ops::TIMES)
                }
                Some(info) => (Infix::Op(info), info.power),
                None if starts_operand(&next.kind) => (Infix::Product, ops::TIMES),
                None => return Ok(None),
            },
            ref kind if starts_operand(kind) => (Infix::Product, ops::TIMES),
            _ => return Ok(None),
        };
        if power <= min {
            return Ok(None);
        }
        if let Infix::Call(_) | Infix::Part(_) = infix {
            self.skip()?;
        }
        Ok(Some(infix))
    }

    /// Takes the token that starts an operand, and says what it starts.
    #[inline(never)]
    fn prefix_token(&mut self, ctx: &Contexts) -> Result<Prefix, ParseError> {
        let token = self.bump()?;
        if SPANS {
            self.starts.push(token.span.start);
        }
        let TokenKind::Op(op) = token.kind else {
            // `sym:` and `blank:` (not `blank.:`) start a pattern or an
            // optional pattern.
            let named = matches!(token.kind, TokenKind::Symbol(_));
            let blank = matches!(&token.kind, TokenKind::Blank(b) if !b.optional);
            let span = token.span;
            let atom = self.atom(ctx, token)?;
            if SPANS {
                self.record(&atom, span);
            }
            if (named || blank) && self.take_colon()? {
                return Ok(if named {
                    Prefix::Pattern(atom)
                } else {
                    Prefix::Optional(atom)
                });
            }
            return Ok(Prefix::Atom(Term::atom(atom)));
        };
        Ok(match op {
            Op::LParen => Prefix::Paren(token.span),
            Op::LBrace => Prefix::Brace(token.span),
            Op::LAssoc => Prefix::Association(token.span),
            Op::Minus => Prefix::Sign(Sign::Minus),
            Op::Plus => Prefix::Sign(Sign::Plus),
            Op::Bang => Prefix::Not(1),
            Op::BangBang => Prefix::Not(2),
            Op::PlusPlus => Prefix::Pre(system::PreIncrement),
            Op::MinusMinus => Prefix::Pre(system::PreDecrement),
            Op::SemiSemi => Prefix::Span,
            Op::PartialD => Prefix::PartialD,
            Op::LessLess => {
                let file = self.file_name()?;
                Prefix::Atom(Term::new(normal(Expr::symbol(system::Get), vec![file])))
            }
            _ => return Err(self.unexpected(&token, "an expression")),
        })
    }

    /// Takes a `:` after a symbol or blank, unless it ends the `p` of an
    /// enclosing `sym:p` or begins a new statement.
    #[inline(never)]
    fn take_colon(&mut self) -> Result<bool, ParseError> {
        if self.in_pattern || self.next_op()? != Some(Op::Colon) {
            return Ok(false);
        }
        self.skip()?;
        Ok(true)
    }

    /// Takes the `=`, `:=` or `=.` of `f /: lhs = rhs`, giving the head and
    /// whether a right-hand side follows.
    #[inline(never)]
    fn tag_assignment(&mut self) -> Result<(SymbolId, bool), ParseError> {
        let token = self.bump()?;
        Ok(match token.kind {
            TokenKind::Op(Op::Equal) => (system::TagSet, true),
            TokenKind::Op(Op::ColonEqual) => (system::TagSetDelayed, true),
            TokenKind::Op(Op::EqualDot) => (system::TagUnset, false),
            _ => return Err(self.unexpected(&token, "`=`, `:=` or `=.`")),
        })
    }

    /// The subscript after `∂`: `_x`, or `_{` with the `{` taken.
    #[inline(never)]
    fn subscript(&mut self, ctx: &Contexts) -> Result<Subscript, ParseError> {
        let token = self.bump()?;
        if let TokenKind::Blank(blank) = &token.kind
            && blank.name.is_none()
            && blank.kind == BlankKind::Blank
        {
            match blank.head.as_deref() {
                Some(name) => {
                    return ctx
                        .resolve(name)
                        .map(|x| Subscript::Name(Expr::symbol(x)))
                        .map_err(|e| ParseError::new(ErrorKind::Symbol(e), token.span));
                }
                None => {
                    if let Some(open) = self.take_op(Op::LBrace)? {
                        return Ok(Subscript::Brace(open));
                    }
                    return Err(self.unexpected_next("a variable, or `{`, after `∂_`"));
                }
            }
        }
        Err(self.unexpected(&token, "`_x` or `_{x, y}` after `∂`"))
    }

    /// The file name after `<<`, `>>` or `>>>`, which the lexer reads
    /// differently from other text.
    #[inline(never)]
    fn file_name(&mut self) -> Result<Expr, ParseError> {
        debug_assert!(self.peeked.is_none() && self.peeked2.is_none());
        match self.lexer.file_name()? {
            Some(token) => {
                self.last = token.span;
                let TokenKind::String(name) = token.kind else {
                    unreachable!("file names are strings")
                };
                Ok(Expr::string(name))
            }
            None => Err(self.unexpected_next("a file name")),
        }
    }

    /// The `tag` of `f::tag`: a name without context, or a string.
    #[inline(never)]
    fn message_tag(&mut self) -> Result<Expr, ParseError> {
        let token = self.bump()?;
        match token.kind {
            TokenKind::Symbol(name) if !name.contains('`') => Ok(Expr::string(name)),
            TokenKind::String(name) => Ok(Expr::string(name)),
            _ => Err(self.unexpected(&token, "a message name")),
        }
    }

    /// Whether an expression starts next, in the same statement.
    #[inline(never)]
    fn starts_next_expression(&mut self) -> Result<bool, ParseError> {
        let at_top = self.open.is_empty();
        let next = self.peek()?;
        Ok(!(at_top && next.newline_before) && starts_expression(&next.kind))
    }

    /// Whether a part of a span starts next: an expression other than
    /// another `;;`.
    #[inline(never)]
    fn starts_span_part(&mut self) -> Result<bool, ParseError> {
        let at_top = self.open.is_empty();
        let next = self.peek()?;
        Ok(!(at_top && next.newline_before)
            && next.kind != TokenKind::Op(Op::SemiSemi)
            && starts_expression(&next.kind))
    }

    /// Takes the `;;` before the third part of a span, if a part follows
    /// it.
    #[inline(never)]
    fn take_third_span_part(&mut self) -> Result<bool, ParseError> {
        if self.next_op()? != Some(Op::SemiSemi) {
            return Ok(false);
        }
        let at_top = self.open.is_empty();
        let after = self.peek2()?;
        let part = !(at_top && after.newline_before)
            && after.kind != TokenKind::Op(Op::SemiSemi)
            && starts_expression(&after.kind);
        if part {
            self.skip()?;
        }
        Ok(part)
    }

    /// Takes the next token, already looked at.
    #[inline(never)]
    fn skip(&mut self) -> Result<(), ParseError> {
        self.bump().map(drop)
    }

    /// The next operator, if it continues the expression (see
    /// [`next_infix`](Self::next_infix)).
    #[inline(never)]
    fn next_op(&mut self) -> Result<Option<Op>, ParseError> {
        let at_top = self.open.is_empty();
        let next = self.peek()?;
        if at_top && next.newline_before {
            return Ok(None);
        }
        Ok(match next.kind {
            TokenKind::Op(op) => Some(op),
            _ => None,
        })
    }

    /// Takes the next operator if it continues the run of `info`.
    #[inline(never)]
    fn take_same_run(&mut self, info: &OpInfo) -> Result<bool, ParseError> {
        let next = self.next_op()?.and_then(ops::infix);
        if !next.is_some_and(|next| ops::same_run(info, next)) {
            return Ok(false);
        }
        self.skip()?;
        Ok(true)
    }

    /// Takes the next comparison operator.
    #[inline(never)]
    fn take_comparison(&mut self) -> Result<Option<SymbolId>, ParseError> {
        let next = self.next_op()?.and_then(ops::infix);
        let Some(next) = next.filter(|next| next.form == Form::Chain) else {
            return Ok(None);
        };
        self.skip()?;
        Ok(Some(next.head))
    }

    /// Takes a `+` or `-` between terms.
    #[inline(never)]
    fn take_sum_op(&mut self) -> Result<Option<Op>, ParseError> {
        let next = self.next_op()?;
        let Some(op) = next.filter(|op| matches!(op, Op::Plus | Op::Minus)) else {
            return Ok(None);
        };
        self.bump()?;
        Ok(Some(op))
    }

    /// Takes a `*` between factors, or finds one more factor without it.
    #[inline(never)]
    fn take_factor(&mut self) -> Result<bool, ParseError> {
        let at_top = self.open.is_empty();
        let next = self.peek()?;
        if at_top && next.newline_before {
            return Ok(false);
        }
        if next.kind == TokenKind::Op(Op::Star) {
            self.bump()?;
            return Ok(true);
        }
        if !starts_operand(&next.kind) {
            return Ok(false);
        }
        if next.newline_before {
            self.warn_here(WarningKind::LineBreakProduct)?;
        }
        Ok(true)
    }

    /// Records a warning about the space between the last token taken and
    /// the next one.
    #[inline(never)]
    fn warn_here(&mut self, kind: WarningKind) -> Result<(), ParseError> {
        let span = Span::new(self.last.end, self.peek()?.span.start);
        self.warnings.push(Warning::new(kind, span));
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

    /// Takes the closing `op`.
    #[inline(never)]
    fn close(&mut self, op: Op, expected: &'static str) -> Result<(), ParseError> {
        let token = self.bump()?;
        if token.kind == TokenKind::Op(op) {
            Ok(())
        } else {
            Err(self.unexpected(&token, expected))
        }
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
                let expected = match close {
                    Op::RBracket => "`,` or `]`",
                    Op::RAssoc => "`,` or `|>`",
                    _ => "`,` or `}`",
                };
                Err(self.unexpected(&token, expected))
            }
        }
    }

    /// An expression made of one token that is not an operator.
    #[inline(never)]
    fn atom(&mut self, ctx: &Contexts, token: Token<'s>) -> Result<Expr, ParseError> {
        Ok(match token.kind {
            TokenKind::Symbol(name) => {
                if let Some(&id) = self.names.get(&name) {
                    return Ok(Expr::symbol(id));
                }
                let id = ctx
                    .resolve(&name)
                    .map_err(|e| ParseError::new(ErrorKind::Symbol(e), token.span))?;
                self.names.insert(name, id);
                Expr::symbol(id)
            }
            TokenKind::Number(n) => Expr::number(n),
            TokenKind::String(s) => Expr::string(s),
            TokenKind::Blank(blank) => {
                let resolve = |name: &str| {
                    ctx.resolve(name)
                        .map(Expr::symbol)
                        .map_err(|e| ParseError::new(ErrorKind::Symbol(e), token.span))
                };
                let head = match blank.kind {
                    BlankKind::Blank => system::Blank,
                    BlankKind::Sequence => system::BlankSequence,
                    BlankKind::NullSequence => system::BlankNullSequence,
                };
                let args = blank.head.as_deref().map(resolve).transpose()?;
                let mut expr = normal(Expr::symbol(head), args.into_iter().collect());
                if let Some(name) = blank.name.as_deref() {
                    expr = normal(Expr::symbol(system::Pattern), vec![resolve(name)?, expr]);
                }
                if blank.optional {
                    expr = normal(Expr::symbol(system::Optional), vec![expr]);
                }
                expr
            }
            TokenKind::Slot(SlotArg::Index(n)) => {
                normal(Expr::symbol(system::Slot), vec![Expr::number(n)])
            }
            TokenKind::Slot(SlotArg::Name(name)) => {
                normal(Expr::symbol(system::Slot), vec![Expr::string(name)])
            }
            TokenKind::SlotSequence(n) => {
                normal(Expr::symbol(system::SlotSequence), vec![Expr::number(n)])
            }
            TokenKind::Out(out) => {
                let args = match out {
                    OutArg::Last => vec![],
                    OutArg::Back(n) => vec![Expr::from(-i64::try_from(n).unwrap_or(i64::MAX))],
                    OutArg::Line(n) => vec![Expr::number(n)],
                };
                normal(Expr::symbol(system::Out), args)
            }
            _ => return Err(self.unexpected(&token, "an expression")),
        })
    }
}

/// What starts an operand.
#[derive(Debug)]
enum Prefix {
    /// A symbol, number or string.
    Atom(Term),
    /// `(` at this span.
    Paren(Span),
    /// `{` at this span.
    Brace(Span),
    /// `<|` at this span.
    Association(Span),
    /// `-` or `+`.
    Sign(Sign),
    /// `!` (1) or `!!` (2).
    Not(u8),
    /// `sym:`, with the `:` taken.
    Pattern(Expr),
    /// `++` or `--`: `PreIncrement` or `PreDecrement`.
    Pre(SymbolId),
    /// `;;`: `Span[1, ...]`.
    Span,
    /// `∂`: `D[f, x]`.
    PartialD,
    /// `blank:`, with the `:` taken.
    Optional(Expr),
}

/// The subscript of `∂`.
enum Subscript {
    /// `_x`.
    Name(Expr),
    /// `_{` at this span, already taken.
    Brace(Span),
}

/// What continues an expression.
#[derive(Debug, Clone, Copy)]
enum Infix {
    /// `[` at this span, already taken: `f[x]`.
    Call(Span),
    /// `[[` at this span, already taken: `e[[i]]`.
    Part(Span),
    /// `*` or the start of another factor: `a b`.
    Product,
    /// Any other operator in the table.
    Op(&'static OpInfo),
}

/// A sign in front of an operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    None,
    Minus,
    Plus,
}

/// An operand whose sign in front may still be pending, because where it
/// goes depends on what follows (deviation 12): `-2` is a number, `-2 b`
/// is `Times[-2, b]`, `-x y` is `Times[-1, x, y]`, and `-x` alone is
/// `Times[-1, x]`. A pending `+` is dropped in a sum (`a + +b`) and
/// otherwise gives `Plus[x]`, as in Mathematica.
#[derive(Debug)]
struct Term {
    expr: Expr,
    sign: Sign,
    /// `expr` is a number written without sign or parentheses.
    literal: bool,
}

impl Term {
    #[inline(never)]
    fn new(expr: Expr) -> Term {
        Term {
            expr,
            sign: Sign::None,
            literal: false,
        }
    }

    /// An atom read from one token.
    #[inline(never)]
    fn atom(expr: Expr) -> Term {
        let literal = expr.as_number().is_some();
        Term {
            expr,
            sign: Sign::None,
            literal,
        }
    }

    /// `sign` in front of this operand. The operand's own pending sign
    /// is applied first: `- -2` is `Times[-1, -2]`, as in Mathematica.
    #[inline(never)]
    fn signed<const SPANS: bool>(self, parser: &mut Reader<'_, SPANS>, sign: Sign) -> Term {
        let literal = self.literal && self.sign == Sign::None;
        Term {
            expr: self.settle(parser),
            sign,
            literal,
        }
    }

    /// The expression, with the sign applied. A term with a sign written in
    /// front gets its span, kept in [`Reader::signed`].
    #[inline]
    fn settle<const SPANS: bool>(self, parser: &mut Reader<'_, SPANS>) -> Expr {
        if self.sign == Sign::None {
            self.expr
        } else if SPANS {
            self.settle_signed(parser)
        } else {
            self.into_expr()
        }
    }

    #[inline(never)]
    fn settle_signed<const SPANS: bool>(self, parser: &mut Reader<'_, SPANS>) -> Expr {
        let spans = &mut parser.spans;
        let operand = self.expr.clone();
        let address = operand.as_ptr() as usize;
        let span = (parser.signed.iter())
            .rposition(|&(a, _)| a == address)
            .map(|i| parser.signed.swap_remove(i).1);
        let negated = self.sign == Sign::Minus && self.literal;
        let expr = self.into_expr();
        if negated {
            spans.forget(&operand);
        }
        if let Some(span) = span {
            spans.record(&expr, span);
        }
        expr
    }

    /// The expression as a term of a sum, where a `+` in front is dropped.
    #[inline(never)]
    fn term_of_sum<const SPANS: bool>(self, parser: &mut Reader<'_, SPANS>) -> Expr {
        if self.sign == Sign::Plus {
            self.expr
        } else {
            self.settle(parser)
        }
    }

    /// Pushes the expression as the first factor of a product, where a
    /// `-` in front becomes the factor `-1`, or negates a number.
    #[inline(never)]
    fn push_factor<const SPANS: bool>(self, parser: &mut Reader<'_, SPANS>, args: &mut Vec<Expr>) {
        if self.sign == Sign::Minus && !self.literal {
            args.push(Expr::from(-1));
            args.push(self.expr);
        } else {
            args.push(self.settle(parser));
        }
    }

    /// The expression, with the sign applied.
    #[inline(never)]
    fn into_expr(self) -> Expr {
        match self.sign {
            Sign::None => self.expr,
            Sign::Minus if self.literal => negate(&self.expr),
            Sign::Minus => normal(Expr::symbol(system::Times), vec![Expr::from(-1), self.expr]),
            Sign::Plus => normal(Expr::symbol(system::Plus), vec![self.expr]),
        }
    }
}

/// The start of an operand with no span to record.
const NO_SPAN: usize = usize::MAX;

/// The negated number `expr`.
fn negate(expr: &Expr) -> Expr {
    let n = expr.as_number().expect("a number literal");
    Expr::number(-n.clone())
}

/// `Less[a, b, c]` for one kind of comparison, otherwise
/// `Inequality[a, Less, b, LessEqual, c]`.
#[inline(never)]
fn comparison(heads: Vec<SymbolId>, operands: Vec<Expr>) -> Expr {
    if heads.iter().all(|&h| h == heads[0]) {
        return normal(Expr::symbol(heads[0]), operands);
    }
    let mut args = Vec::with_capacity(2 * operands.len() - 1);
    let mut operands = operands.into_iter();
    args.extend(operands.next());
    for (head, operand) in heads.into_iter().zip(operands) {
        args.push(Expr::symbol(head));
        args.push(operand);
    }
    normal(Expr::symbol(system::Inequality), args)
}

/// Whether a token of this kind can start an operand, and so a further
/// factor of a product written without `*`: `2 x`, `a (b + c)`.
fn starts_operand(kind: &TokenKind<'_>) -> bool {
    matches!(
        kind,
        TokenKind::Symbol(_)
            | TokenKind::Number(_)
            | TokenKind::String(_)
            | TokenKind::Blank(_)
            | TokenKind::Slot(_)
            | TokenKind::SlotSequence(_)
            | TokenKind::Out(_)
            | TokenKind::Op(Op::LParen | Op::LBrace | Op::LAssoc | Op::LessLess | Op::PartialD)
    )
}

/// Whether a token of this kind can start an expression: an operand, or a
/// prefix operator.
fn starts_expression(kind: &TokenKind<'_>) -> bool {
    starts_operand(kind) || matches!(kind, TokenKind::Op(op) if ops::prefix(*op).is_some())
}

/// `head[args]`, out of line (see `Reader::expr`).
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

/// Reads `src` as exactly one statement, without its warnings: use a
/// [`Parser`] to get them too.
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
