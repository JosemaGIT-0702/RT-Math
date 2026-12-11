// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tab completion of symbol names.
//!
//! The names offered are the symbols that exist: the ``System` `` symbols
//! RT-Math knows, and every symbol read so far. Without a context mark the
//! word completes to short names, as they would be typed: only symbols
//! whose short name reads back as them (as printers decide). With one
//! (``Global`x``, `` `x``) it completes full names. Nothing is completed
//! inside strings and comments.

use reedline::{Completer, CompletionResult, Span, Suggestion};
use rtm_core::SymbolId;
use rtm_lang::Contexts;

use crate::highlight::{Class, classify};

/// The names that complete `prefix`, sorted, each with its context.
pub fn candidates(prefix: &str, contexts: &Contexts) -> Vec<(String, String)> {
    if prefix.is_empty() {
        return Vec::new();
    }
    let full_prefix = match prefix.strip_prefix('`') {
        Some(relative) => Some(format!("{}{relative}", contexts.context())),
        None if prefix.contains('`') => Some(prefix.to_owned()),
        None => None,
    };
    let mut names: Vec<(String, String)> = SymbolId::all()
        .filter(|id| !id.is_temporary())
        .filter_map(|id| {
            let name = id.name();
            let shown = match &full_prefix {
                // Written as typed: a relative name stays relative.
                Some(full) => {
                    if !name.as_str().starts_with(full.as_str()) {
                        return None;
                    }
                    match prefix.strip_prefix('`') {
                        Some(_) => name.as_str()[contexts.context().len() - 1..].to_owned(),
                        None => name.as_str().to_owned(),
                    }
                }
                None => {
                    if !name.short().starts_with(prefix) || !contexts.prints_short(id) {
                        return None;
                    }
                    name.short().to_owned()
                }
            };
            Some((shown, name.context().to_owned()))
        })
        .collect();
    // No duplicates to remove: a short name is offered only for the one
    // symbol it reads as, and full names are unique.
    names.sort();
    names
}

/// Where the name being typed before byte `pos` starts: after the last
/// character that cannot be part of a name, and after any digits there
/// (`2x` is `2*x`).
pub fn word_start(line: &str, pos: usize) -> usize {
    let before = &line[..pos];
    let start = before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_alphanumeric() || c == '$' || c == '`')
        .last()
        .map_or(pos, |(i, _)| i);
    let digits = line[start..pos]
        .chars()
        .take_while(char::is_ascii_digit)
        .count();
    start + digits
}

/// Whether byte `pos` is inside a string or a comment: after its start,
/// and before its end or with it still open.
pub fn inside_text(line: &str, pos: usize, contexts: &Contexts) -> bool {
    classify(line, pos, contexts)
        .into_iter()
        .any(|(range, class)| {
            let text = &line[range.clone()];
            let closed = match class {
                Class::String => text.len() >= 2 && text.ends_with('"'),
                Class::Comment => text.len() >= 4 && text.ends_with("*)"),
                _ => return false,
            };
            range.start < pos && (pos < range.end || (pos == range.end && !closed))
        })
}

/// The REPL's completer.
///
/// Like the highlighter, it reads with its own copy of the session's
/// contexts (Phase 2 shares them).
#[derive(Debug)]
pub struct NameCompleter {
    /// The contexts names are resolved with.
    pub contexts: Contexts,
}

impl Completer for NameCompleter {
    fn complete(&mut self, line: &str, pos: usize) -> CompletionResult {
        if inside_text(line, pos, &self.contexts) {
            return CompletionResult::fresh(Vec::new());
        }
        let start = word_start(line, pos);
        let suggestions: Vec<Suggestion> = candidates(&line[start..pos], &self.contexts)
            .into_iter()
            .map(|(value, context)| Suggestion {
                value,
                description: Some(context),
                span: Span::new(start, pos),
                ..Suggestion::default()
            })
            .collect();
        CompletionResult::fresh(suggestions)
    }
}

#[cfg(test)]
mod tests;
