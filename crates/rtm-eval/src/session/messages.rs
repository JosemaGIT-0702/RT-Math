// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Issuing messages: printing them as events, recording them in
//! `$MessageList` and logging them as failures in `$MessageFailures`.
//! Both describe the statement being evaluated *(decided 2026-12-15)*.

use std::borrow::Cow;
use std::collections::HashMap;

use rtm_core::{EvalStamp, Expr, SymbolId, system};
use rtm_lang::input_form;

use super::Session;
use crate::builtins::REGISTRY;
use crate::failure::{Failure, Message, Severity, fill};
use crate::kernel::Event;

/// How many times a message prints in one statement before
/// `General::stop`, as in Mathematica.
const REPEATS: u32 = 3;

/// The messages of the statement being evaluated.
#[derive(Debug, Default)]
pub(crate) struct Log {
    /// `$MessageList`: `HoldForm[f::tag]` for each message issued.
    pub(crate) names: Vec<Expr>,
    /// `$MessageFailures`: the failure each message is logged as.
    pub(crate) failures: Vec<Expr>,
    /// How many times each message was issued.
    counts: HashMap<(SymbolId, Cow<'static, str>), u32>,
}

impl Log {
    /// Whether no message was issued.
    pub(crate) fn is_empty(&self) -> bool {
        self.counts.is_empty()
    }
}

impl Session {
    /// Issues the message of `failure`: sends it, unless `General::stop`
    /// silenced it, and logs it. Its text is the registered one, or
    /// `text` if given.
    pub(crate) fn message(&mut self, failure: &Failure, severity: Severity, text: Option<&str>) {
        // A built-in's tag is borrowed: counting allocates nothing.
        let key = (failure.symbol, failure.tag.clone());
        let count = self.log.counts.entry(key).or_insert(0);
        *count += 1;
        let count = *count;
        if count > REPEATS {
            return;
        }
        self.send_message(failure, severity, text);
        if count == REPEATS {
            let stop = Failure::new(system::General, "stop", [failure.name()]);
            self.send_message(&stop, Severity::Warning, None);
        }
    }

    fn send_message(&mut self, failure: &Failure, severity: Severity, text: Option<&str>) {
        let print = |e: &Expr| input_form(e, &self.contexts).to_string();
        let params: Vec<String> = failure.params.iter().map(print).collect();
        let text = match text {
            Some(text) => text.to_owned(),
            None => match self.text(failure.symbol, &failure.tag) {
                Some(text) => fill(&text, &params),
                None => {
                    // Mathematica's words: `-- Message text not found --
                    // (1)(2)`.
                    let mut text = String::from("-- Message text not found --");
                    if !params.is_empty() {
                        text.push(' ');
                    }
                    for p in &params {
                        text.push_str(&format!("({p})"));
                    }
                    text
                }
            },
        };
        let name = format!("{}::{}", print(&Expr::symbol(failure.symbol)), failure.tag);
        let expr = failure.logged(severity);
        self.log
            .names
            .push(Expr::normal(system::HoldForm, [failure.name()]));
        self.log.failures.push(expr.clone());
        // `$MessageList` and `$MessageFailures` changed.
        self.stamp = EvalStamp::fresh();
        self.send(Event::Message(Message {
            name,
            text,
            severity,
            expr,
        }));
    }

    /// The text of `symbol::tag`: the session's, the registered one, or
    /// else `General::tag`'s, the session's first.
    fn text(&self, symbol: SymbolId, tag: &str) -> Option<Cow<'static, str>> {
        let own = |symbol| {
            self.message_text(symbol, tag).map(Cow::Owned).or_else(|| {
                REGISTRY
                    .own_message(symbol, tag)
                    .map(|m| Cow::Borrowed(m.text))
            })
        };
        own(symbol).or_else(|| own(system::General))
    }

    /// Sends `event` to the caller of the input being evaluated, if it
    /// still listens.
    pub(crate) fn send(&self, event: Event) {
        if let Some(events) = &self.events {
            let _ = events.send(event);
        }
    }
}

#[cfg(test)]
mod tests;
