// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A session: everything a running RT-Math program changes (RFC 0007,
//! "Sessions"). It lives on the kernel's thread and nowhere else.

mod messages;
mod symbols;

use std::sync::mpsc::Sender;

use rtm_core::{EvalStamp, system};
use rtm_lang::{Contexts, Parsed, Parser, Warning};

use crate::definitions::{Place, Rule, Rules, TooDeep};
use crate::eval::{Evaluator, Source};
use crate::failure::{Failure, Severity, location};
use crate::kernel::{AbortHandle, Event, Input, Request};

pub(crate) use messages::Log;
pub(crate) use symbols::Symbols;

/// The settings of a session, with Mathematica's names and defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    /// `$RecursionLimit`: how deeply evaluations may nest.
    pub(crate) recursion_limit: usize,
    /// `$IterationLimit`: how many times the result of a rule may be
    /// evaluated again for one expression.
    pub(crate) iteration_limit: usize,
    /// `$MatchStepLimit`: steps one pattern match may take (RFC 0007,
    /// "Pattern matching").
    pub(crate) match_step_limit: u64,
    /// `$MaxResultSize`: the estimated size, in bytes, of the largest
    /// result allowed (RFC 0007, "Resource limits").
    pub(crate) max_result_size: u64,
    /// `$ModuleNumber`: the number of the next `Module`'s symbols.
    pub(crate) module_number: u64,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            recursion_limit: 1024,
            iteration_limit: 4096,
            match_step_limit: 100_000_000,
            max_result_size: 2 << 30,
            module_number: 1,
        }
    }
}

/// A session.
#[derive(Debug)]
pub(crate) struct Session {
    /// `$Context` and `$ContextPath`.
    pub(crate) contexts: Contexts,
    /// The contexts each `Begin` left, the last one's last, for `End`.
    pub(crate) begun: Vec<Box<str>>,
    /// The contexts as each `BeginPackage` found them, with its package's
    /// context, the last one's last, for `EndPackage`.
    pub(crate) packages: Vec<(Contexts, Box<str>)>,
    /// The stamp of expressions evaluated under the current definitions;
    /// a fresh one whenever a definition, attribute or value changes.
    pub(crate) stamp: EvalStamp,
    pub(crate) settings: Settings,
    pub(crate) abort: AbortHandle,
    pub(crate) symbols: Symbols,
    /// The messages of the statement being evaluated.
    pub(crate) log: Log,
    /// Where the events of the input being evaluated go.
    events: Option<Sender<Event>>,
    /// The stamp when temporary symbols were last collected.
    collected: EvalStamp,
}

impl Session {
    pub(crate) fn new(abort: AbortHandle) -> Session {
        let stamp = EvalStamp::fresh();
        Session {
            contexts: Contexts::default(),
            begun: Vec::new(),
            packages: Vec::new(),
            stamp,
            settings: Settings::default(),
            abort,
            symbols: Symbols::new(),
            log: Log::default(),
            events: None,
            collected: stamp,
        }
    }

    /// Evaluates the input of `request`, sending its events. A caller that
    /// stopped listening does not stop the evaluation: its side effects
    /// still happen, in order.
    pub(crate) fn run(&mut self, request: Request) {
        self.abort.clear();
        self.events = Some(request.events);
        match request.input {
            Input::Expr(e) => {
                self.start_statement();
                let value = Evaluator::top(self, &e, None);
                self.send(Event::Result(value));
                self.collect();
            }
            Input::Source(src) => {
                // Spans give the failures their locations.
                let mut parser = Parser::new(&src).with_spans();
                // Each statement is read with the contexts the ones before
                // left.
                while let Some(statement) = parser.next_statement(&self.contexts) {
                    match statement {
                        Ok(parsed) => self.statement(&src, &parsed),
                        Err(error) => self.send(Event::SyntaxError(error)),
                    }
                }
            }
        }
        self.events = None;
    }

    /// Evaluates the statement `parsed`, read from `text`, and sends its
    /// messages and value.
    fn statement(&mut self, text: &str, parsed: &Parsed) {
        self.start_statement();
        for warning in &parsed.warnings {
            self.syntax_warning(text, warning);
        }
        let source = Source {
            text,
            spans: &parsed.spans,
            statement: parsed.span,
        };
        let value = Evaluator::top(self, &parsed.expr, Some(source));
        self.send(Event::Result(value));
        self.collect();
    }

    /// Frees the temporary symbols nothing refers to any more, after a
    /// statement, once its value is sent (RFC 0007, "Scoping and
    /// contexts"). Only after a statement that made temporary symbols or
    /// changed a definition, attribute or value: a temporary symbol only
    /// a value let go of by the caller referred to waits for the next.
    fn collect(&mut self) {
        if self.stamp == self.collected && !self.symbols.made_temporaries() {
            return;
        }
        if self.symbols.collect() {
            // Their definitions went.
            self.stamp = EvalStamp::fresh();
        }
        self.collected = self.stamp;
    }

    /// Empties the log: `$MessageList` and `$MessageFailures` describe the
    /// statement being evaluated.
    fn start_statement(&mut self) {
        if !self.log.is_empty() {
            self.log = Log::default();
            // Their values changed.
            self.stamp = EvalStamp::fresh();
        }
    }

    /// Issues a parse warning as the message `Syntax::tag`, with RT-Math's
    /// text.
    fn syntax_warning(&mut self, text: &str, warning: &Warning) {
        let (symbol, tag) = warning.kind().message_name();
        debug_assert_eq!(symbol, "Syntax");
        let mut failure = Failure::new(system::Syntax, tag, []);
        failure.location = Some(location(text, warning.span()));
        let words = warning.to_string();
        self.message(&failure, Severity::Warning, Some(&words));
    }

    /// Adds `rule` to the definitions of `id` at `place`, replacing the one
    /// with the same left side. Expressions evaluated before are evaluated
    /// again. `room` is the evaluator's stack check.
    ///
    /// # Errors
    ///
    /// When the left sides are too deep to compare.
    pub(crate) fn define(
        &mut self,
        id: rtm_core::SymbolId,
        place: Place,
        rule: Rule,
        room: &dyn Fn() -> bool,
    ) -> Result<(), TooDeep> {
        self.symbols.rules_mut(id, place).insert(rule, room)?;
        self.stamp = EvalStamp::fresh();
        Ok(())
    }

    /// Removes the definition of `id` at `place` whose left side is the
    /// same as `lhs`; whether there was one.
    ///
    /// # Errors
    ///
    /// As [`define`](Self::define).
    pub(crate) fn undefine(
        &mut self,
        id: rtm_core::SymbolId,
        place: Place,
        lhs: &rtm_core::Expr,
        room: &dyn Fn() -> bool,
    ) -> Result<bool, TooDeep> {
        let removed = self.symbols.rules_mut(id, place).remove(lhs, room)?;
        if removed {
            self.stamp = EvalStamp::fresh();
        }
        Ok(removed)
    }

    /// Replaces the definitions of `id` at `place` with `rules`.
    pub(crate) fn set_rules(&mut self, id: rtm_core::SymbolId, place: Place, rules: Rules) {
        self.symbols.set_rules(id, place, rules);
        self.stamp = EvalStamp::fresh();
    }

    /// Removes the definitions of `id` at `places`.
    pub(crate) fn clear(&mut self, id: rtm_core::SymbolId, places: &[Place]) {
        if self.symbols.clear(id, places) {
            self.stamp = EvalStamp::fresh();
        }
    }

    /// The text of the message `symbol::tag` the session defines
    /// (`f::tag = "…"`), if it defines one as a string.
    pub(crate) fn message_text(&self, symbol: rtm_core::SymbolId, tag: &str) -> Option<String> {
        let rules = self.symbols.rules(symbol, Place::Message)?;
        let name = rtm_core::Expr::normal(
            rtm_core::system::MessageName,
            [rtm_core::Expr::symbol(symbol), rtm_core::Expr::string(tag)],
        );
        rules.literal(&name)?.rhs.expr().as_str().map(str::to_owned)
    }

    /// Gives `id` the attributes `attributes`. Expressions evaluated before
    /// are evaluated again: the change may change their values.
    pub(crate) fn set_attributes(
        &mut self,
        id: rtm_core::SymbolId,
        attributes: rtm_core::Attributes,
    ) {
        if self.symbols.attributes(id) != attributes {
            self.symbols.set_attributes(id, attributes);
            self.stamp = EvalStamp::fresh();
        }
    }
}
