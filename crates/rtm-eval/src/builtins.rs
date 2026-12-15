// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Built-in functions, and the table they register in (RFC 0007, "Crates
//! and layering").
//!
//! Each built-in symbol registers a [`Builtin`]: its attributes, its
//! messages with their severities, and its Rust function, or none for a
//! symbol that only stands for itself (`List`, `Hold`, `Rule`). Every other
//! reserved ``System` `` name is `Protected` and nothing else, and calling
//! it gives a `Failure` with `General::unavail` (RFC 0007, "Built-in
//! names").
//!
//! The modules register by area; [`TABLE`] lists them.

mod association;
mod attributes;
mod control;
mod structure;

use std::collections::HashMap;
use std::sync::LazyLock;

use rtm_core::{Attribute, Attributes, Expr, SymbolId, system};

use crate::eval::{self, Evaluator};
use crate::failure::Failure;

/// A built-in symbol, as it registers.
#[derive(Debug)]
pub(crate) struct Builtin {
    pub(crate) symbol: SymbolId,
    /// All its attributes, as Mathematica gives them (`Protected`
    /// included).
    pub(crate) attributes: &'static [Attribute],
    /// The messages issued under its name. A message not found under the
    /// symbol is looked for under `General`, as in Mathematica.
    pub(crate) messages: &'static [Message],
    /// What a call does; `None` for a symbol whose calls stay as they are.
    pub(crate) function: Option<Function>,
}

/// A message text, `` `1` `` and so on standing for its parameters.
#[derive(Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "messages print in step 5e"))]
pub(crate) struct Message {
    pub(crate) tag: &'static str,
    pub(crate) text: &'static str,
    pub(crate) severity: Severity,
}

/// What a message reports (RFC 0007, "Messages and failures").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Severity {
    /// The call cannot be done: it evaluates to a `Failure`.
    Error,
    /// Something to know: the call's value is Mathematica's.
    #[expect(dead_code, reason = "warnings come with step 5e")]
    Warning,
}

/// A built-in function: given the call, with its arguments evaluated as
/// its attributes say, what it does.
pub(crate) type Function = fn(&mut Evaluator<'_>, &Expr) -> eval::Result<Outcome>;

/// What a built-in function does with a call.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// Nothing: the call stays as it is.
    Unevaluated,
    /// The call's value, evaluated again as the result of a rule is.
    Value(Expr),
    /// An error: the call's value is the `Failure`.
    Failed(Failure),
}

impl From<Failure> for Outcome {
    fn from(failure: Failure) -> Outcome {
        Outcome::Failed(failure)
    }
}

/// The modules' registrations.
const TABLE: &[&[Builtin]] = &[
    structure::BUILTINS,
    control::BUILTINS,
    attributes::BUILTINS,
    association::BUILTINS,
];

/// The messages of `General`, the fallback for every symbol.
const GENERAL: &[Message] = &[
    error(
        "argx",
        "`1` called with `2` arguments; 1 argument is expected.",
    ),
    error(
        "argr",
        "`1` called with 1 argument; `2` arguments are expected.",
    ),
    error(
        "argrx",
        "`1` called with `2` arguments; `3` arguments are expected.",
    ),
    error("ssle", "Symbol or string expected at position `2` in `1`."),
    error(
        "sym",
        "Argument `1` at position `2` is expected to be a symbol.",
    ),
    error("unavail", "`1` is not available in RT-Math yet."),
];

/// An error message.
pub(crate) const fn error(tag: &'static str, text: &'static str) -> Message {
    Message {
        tag,
        text,
        severity: Severity::Error,
    }
}

/// What a symbol's calls do.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// Not a built-in: only definitions apply (Phase 2 step 6).
    Plain,
    /// A built-in whose calls stay as they are.
    Inert,
    /// A built-in function.
    Function(Function),
    /// A reserved name not implemented yet.
    Unavailable,
}

/// The table, indexed for the evaluator.
#[derive(Debug)]
pub(crate) struct Registry {
    /// By symbol index, for the reserved names.
    kinds: Vec<Kind>,
    attributes: Vec<Attributes>,
    messages: HashMap<(SymbolId, &'static str), &'static Message>,
}

/// The registry, the same for every session.
pub(crate) static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::new);

impl Registry {
    fn new() -> Registry {
        let reserved = system::reserved_ids().len();
        let mut registry = Registry {
            kinds: vec![Kind::Unavailable; reserved],
            attributes: vec![Attributes::of(&[Attribute::Protected]); reserved],
            messages: HashMap::new(),
        };
        for message in GENERAL {
            registry
                .messages
                .insert((system::General, message.tag), message);
        }
        // Messages of the evaluator itself, under symbols registered or not.
        for &(symbol, messages) in crate::attributes::MESSAGES {
            for message in messages {
                registry.messages.insert((symbol, message.tag), message);
            }
        }
        for builtin in TABLE.iter().flat_map(|b| b.iter()) {
            let i = builtin.symbol.index();
            assert!(system::is_reserved(builtin.symbol), "{builtin:?}");
            registry.kinds[i] = builtin.function.map_or(Kind::Inert, Kind::Function);
            registry.attributes[i] = Attributes::of(builtin.attributes);
            for message in builtin.messages {
                registry
                    .messages
                    .insert((builtin.symbol, message.tag), message);
            }
        }
        registry
    }

    /// What calls of `id` do.
    pub(crate) fn kind(&self, id: SymbolId) -> Kind {
        match self.kinds.get(id.index()) {
            Some(&kind) => kind,
            #[cfg(test)]
            None => crate::eval::tests::builtin(id).map_or(Kind::Plain, Kind::Function),
            #[cfg(not(test))]
            None => Kind::Plain,
        }
    }

    /// The attributes the reserved names start with, by symbol index.
    pub(crate) fn attributes(&self) -> &[Attributes] {
        &self.attributes
    }

    /// The message `symbol::tag`, or `General::tag`.
    #[cfg_attr(not(test), expect(dead_code, reason = "messages print in step 5e"))]
    pub(crate) fn message(&self, symbol: SymbolId, tag: &str) -> Option<&'static Message> {
        self.messages
            .get(&(symbol, tag))
            .or_else(|| self.messages.get(&(system::General, tag)))
            .copied()
    }
}

/// The `Failure` of calling the reserved name `f`, not implemented yet.
pub(crate) fn unavailable(f: SymbolId) -> Failure {
    Failure::new(system::General, "unavail", [Expr::symbol(f)])
}

#[cfg(test)]
mod tests;
