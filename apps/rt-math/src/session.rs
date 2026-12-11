// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A session: reads what the user submits, numbers the statements and
//! turns each into text, without knowing about terminals.

use std::time::{Duration, Instant};

use rtm_core::{Expr, system};
use rtm_lang::{Contexts, Parser, Span, full_form, input_form, tex_form};

use crate::diagnostic::Diagnostic;

/// The state that lasts from one submission to the next: the contexts
/// names are read with, and the number the next statement gets.
#[derive(Debug)]
pub struct Session {
    contexts: Contexts,
    line: u64,
}

/// The form an output is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `InputForm`: operators, as the user would type them.
    Input,
    /// `FullForm`: every expression as `head[args]`.
    Full,
    /// `TeXForm`: LaTeX math, for pasting into a paper.
    TeX,
}

impl Form {
    /// The form's name, as the wrapper is written: `FullForm`.
    pub fn name(self) -> &'static str {
        match self {
            Form::Input => "InputForm",
            Form::Full => "FullForm",
            Form::TeX => "TeXForm",
        }
    }
}

/// What happened to one statement of a submission.
#[derive(Debug)]
pub enum Event {
    /// The statement was read; here is its text.
    Output(Output),
    /// The statement could not be read. Nothing after it is read either,
    /// since there is no telling where the next statement starts.
    Error(Diagnostic),
    /// The statement asked to end the session (`Quit`, `Exit[]`, `Quit[n]`)
    /// with this exit code. Nothing after it is read.
    Quit(u8),
}

/// One statement read and written back.
#[derive(Debug)]
pub struct Output {
    /// Its number `n`, as in `In[n]` and `Out[n]`.
    pub number: u64,
    /// The text to show.
    pub text: String,
    /// The form asked for with a top-level `FullForm[e]`, `e // InputForm`
    /// or `TeXForm[e]`, if any; without one the text is in `InputForm`.
    pub wrapper: Option<Form>,
    /// What the statement says that it probably does not mean.
    pub warnings: Vec<Diagnostic>,
    /// Where the statement is in the submission.
    pub span: Span,
    /// How long reading and writing it took (evaluating too, once there is
    /// an evaluator).
    pub elapsed: Duration,
}

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

impl Session {
    /// A new session: `Global`` as `$Context`, the first statement is
    /// number 1.
    pub fn new() -> Session {
        Session {
            contexts: Contexts::default(),
            line: 1,
        }
    }

    /// The number the next statement will get (Mathematica's `$Line`).
    pub fn line(&self) -> u64 {
        self.line
    }

    /// The contexts names are read with.
    pub fn contexts(&self) -> &Contexts {
        &self.contexts
    }

    /// Whether `src` is complete, so that it can be submitted, or the
    /// user should be asked for another line: an unclosed bracket, string
    /// or comment, or an operator at the end, `a +`. Text with any other
    /// error is complete: submitting it shows the error.
    pub fn is_complete(&self, src: &str) -> bool {
        is_complete(src, &self.contexts)
    }

    /// Reads a submission, which may hold several statements, one at a
    /// time. Each statement read gets the next number; one that fails to
    /// read gets none. Incomplete text is an error here: ask
    /// [`is_complete`](Session::is_complete) first to read on instead.
    ///
    /// The events come as each statement is done, so that a front end can
    /// show each result before the next statement is read.
    pub fn submit<'a, 's>(&'a mut self, src: &'s str) -> Statements<'a, 's> {
        Statements {
            session: self,
            parser: Parser::new(src),
            done: false,
        }
    }
}

/// Whether `src`, read with `contexts`, is complete: see
/// [`Session::is_complete`]. For a line editor's check, which cannot borrow
/// the session.
pub fn is_complete(src: &str, contexts: &Contexts) -> bool {
    let mut parser = Parser::new(src);
    while let Some(result) = parser.next_statement(contexts) {
        if let Err(error) = result {
            return !error.is_incomplete();
        }
    }
    true
}

/// The events of one submission, from [`Session::submit`].
#[derive(Debug)]
pub struct Statements<'a, 's> {
    session: &'a mut Session,
    parser: Parser<'s>,
    /// Set after a statement that quits.
    done: bool,
}

impl Statements<'_, '_> {
    /// Whether no event is left, so that the one just taken was the last:
    /// nothing but white space and comments follows, or reading stopped.
    /// Known without reading the next statement.
    pub fn at_end(&mut self) -> bool {
        self.done || self.parser.at_end()
    }
}

impl Iterator for Statements<'_, '_> {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        if self.done {
            return None;
        }
        let start = Instant::now();
        let session = &mut *self.session;
        let parsed = match self.parser.next_statement(&session.contexts)? {
            Ok(parsed) => parsed,
            // The parser stops after an error: there is no telling where
            // the next statement starts.
            Err(error) => return Some(Event::Error(Diagnostic::from_error(&error))),
        };
        if let Some(code) = quit_code(&parsed.expr) {
            self.done = true;
            return Some(Event::Quit(code));
        }
        let (wrapper, expr) = unwrap_form(&parsed.expr);
        let text = match wrapper {
            Some(Form::Full) => full_form(expr, &session.contexts).to_string(),
            Some(Form::TeX) => tex_form(expr, &session.contexts).to_string(),
            Some(Form::Input) | None => input_form(expr, &session.contexts).to_string(),
        };
        let number = session.line;
        session.line += 1;
        Some(Event::Output(Output {
            number,
            text,
            wrapper,
            warnings: parsed
                .warnings
                .iter()
                .map(Diagnostic::from_warning)
                .collect(),
            span: parsed.span,
            elapsed: start.elapsed(),
        }))
    }
}

/// Splits off an outermost `FullForm[e]`, `InputForm[e]` or `TeXForm[e]`,
/// which says how to write `e`, as in Mathematica. Only the outermost one:
/// in `FullForm[InputForm[e]]` the inner one is part of what is written.
fn unwrap_form(expr: &Expr) -> (Option<Form>, &Expr) {
    let form = match expr.head().and_then(Expr::as_symbol) {
        Some(system::FullForm) => Form::Full,
        Some(system::InputForm) => Form::Input,
        Some(system::TeXForm) => Form::TeX,
        _ => return (None, expr),
    };
    match expr.args() {
        [inner] => (Some(form), inner),
        _ => (None, expr),
    }
}

/// The exit code if `expr` ends the session: `Quit`, `Exit`, `Quit[]`,
/// `Exit[]`, or `Quit[n]` and `Exit[n]` with `n` from 0 to 255, as in
/// Mathematica. Without an evaluator only these exact forms are known.
fn quit_code(expr: &Expr) -> Option<u8> {
    let is_quit = |e: &Expr| e.is_symbol(system::Quit) || e.is_symbol(system::Exit);
    if is_quit(expr) {
        return Some(0);
    }
    if !expr.head().is_some_and(is_quit) {
        return None;
    }
    match expr.args() {
        [] => Some(0),
        [n] => {
            let n = n.as_number()?.as_integer()?.to_u64()?;
            u8::try_from(n).ok()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
