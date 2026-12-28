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

mod arithmetic;
mod assignment;
mod association;
mod attributes;
mod contexts;
mod control;
mod elementary;
mod expand;
mod function;
mod matching;
mod messages;
mod numeric;
mod options;
mod order;
mod replace;
mod scoping;
mod structure;
mod symbols;
mod values;

pub(crate) use elementary::kernel as numeric_kernel;
pub(crate) use function::{applied as apply_function, attributes as function_attributes};

pub(crate) use values::DEFAULTS;

use std::collections::HashMap;
use std::sync::LazyLock;

use rtm_core::{Attribute, Attributes, Expr, SymbolId, system};

use crate::eval::{self, Evaluator};
use crate::failure::{Failure, Severity};

/// A built-in symbol, as it registers.
#[derive(Debug)]
pub(crate) struct Builtin {
    pub(crate) symbol: SymbolId,
    /// All its attributes, as Mathematica gives them (`Protected`
    /// included).
    pub(crate) attributes: &'static [Attribute],
    /// The messages issued under its name. A message not found under the
    /// symbol is looked for under `General`, as in Mathematica.
    pub(crate) messages: &'static [MessageText],
    /// What a call does; `None` for a symbol whose calls stay as they are.
    pub(crate) function: Option<Function>,
    /// The value of the symbol itself, for a variable such as
    /// `$MessageList`.
    pub(crate) value: Option<Value>,
}

/// A message's text, `` `1` `` and so on standing for its parameters, and
/// what it reports.
#[derive(Debug)]
pub(crate) struct MessageText {
    pub(crate) tag: &'static str,
    pub(crate) text: &'static str,
    pub(crate) severity: Severity,
}

/// The value of a built-in variable.
pub(crate) type Value = fn(&mut Evaluator<'_>) -> Expr;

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
    arithmetic::BUILTINS,
    control::BUILTINS,
    contexts::BUILTINS,
    attributes::BUILTINS,
    association::BUILTINS,
    messages::BUILTINS,
    assignment::BUILTINS,
    symbols::BUILTINS,
    values::BUILTINS,
    replace::BUILTINS,
    matching::BUILTINS,
    order::BUILTINS,
    expand::BUILTINS,
    elementary::BUILTINS,
    function::BUILTINS,
    scoping::BUILTINS,
    numeric::BUILTINS,
];

/// The messages of the evaluator itself, by symbol, whether the symbol is
/// a built-in or not.
const MESSAGES: &[&[(SymbolId, &[MessageText])]] = &[
    crate::attributes::MESSAGES,
    crate::eval::MESSAGES,
    crate::failure::PATTERN_MESSAGES,
];

/// The messages of `General`, the fallback for every symbol.
const GENERAL: &[MessageText] = &[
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
    error(
        "argm",
        "`1` called with `2` arguments; `3` or more arguments are expected.",
    ),
    error(
        "argmu",
        "`1` called with 1 argument; `2` or more arguments are expected.",
    ),
    error("ssle", "Symbol or string expected at position `2` in `1`."),
    error(
        "normal",
        "Nonatomic expression expected at position `1` in `2`.",
    ),
    error(
        "sym",
        "Argument `1` at position `2` is expected to be a symbol.",
    ),
    error("unavail", "`1` is not available in RT-Math yet."),
    error("undef", "`1` is not a defined value in RT-Math."),
    error("infy", "Infinite expression `1` encountered."),
    error("ovfl", "Overflow occurred in computation."),
    error("unfl", "Underflow occurred in computation."),
    error(
        "maxsize",
        "The result of `1` would need more than $MaxResultSize = `2` bytes.",
    ),
    error(
        "argt",
        "`1` called with `2` arguments; `3` or `4` arguments are expected.",
    ),
    error(
        "patop",
        "Pattern `1` contains an inappropriate optional object.",
    ),
    error("wrsym", "Symbol `1` is Protected."),
    error("write", "Tag `1` in `2` is Protected."),
    error("locked", "Symbol `1` is locked."),
    error(
        "sym",
        "Argument `1` at position `2` is expected to be a symbol.",
    ),
    error(
        "nosym",
        "`1` does not contain a symbol to attach a rule to.",
    ),
    error(
        "level",
        "Level specification `1` is not of the form n, {n} or {m, n}.",
    ),
    error("optx", "Unknown option `1` in `2`."),
    error(
        "argb",
        "`1` called with `2` arguments; between `3` and `4` arguments are expected.",
    ),
    error(
        "nonopt",
        "Options expected (instead of `1`) beyond position `2` in `3`. An option must be a rule or a list of rules.",
    ),
    error(
        "opttf",
        "The value of the option `1` -> `2` should be True or False.",
    ),
    error(
        "iopnf",
        "The value of the option `1` -> `2` should be a non-negative integer or Infinity.",
    ),
    error(
        "innf",
        "Non-negative integer or Infinity expected at position `2` in `1`.",
    ),
    error(
        "argm",
        "`1` called with 0 arguments; `2` or more arguments are expected.",
    ),
    warning(
        "stop",
        "Further output of `1` will be suppressed during this calculation.",
    ),
];

/// An error message.
pub(crate) const fn error(tag: &'static str, text: &'static str) -> MessageText {
    MessageText {
        tag,
        text,
        severity: Severity::Error,
    }
}

/// A warning.
pub(crate) const fn warning(tag: &'static str, text: &'static str) -> MessageText {
    MessageText {
        tag,
        text,
        severity: Severity::Warning,
    }
}

/// What a symbol's calls do.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind {
    /// Not a built-in: only definitions apply.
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
    values: Vec<Option<Value>>,
    attributes: Vec<Attributes>,
    messages: HashMap<(SymbolId, &'static str), &'static MessageText>,
}

/// The registry, the same for every session.
pub(crate) static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::new);

impl Registry {
    fn new() -> Registry {
        let reserved = system::reserved_ids().len();
        let mut registry = Registry {
            kinds: vec![Kind::Unavailable; reserved],
            values: vec![None; reserved],
            attributes: vec![Attributes::of(&[Attribute::Protected]); reserved],
            messages: HashMap::new(),
        };
        for message in GENERAL {
            registry
                .messages
                .insert((system::General, message.tag), message);
        }
        for &(symbol, messages) in MESSAGES.iter().copied().flatten() {
            for message in messages {
                registry.messages.insert((symbol, message.tag), message);
            }
        }
        for builtin in TABLE.iter().flat_map(|b| b.iter()) {
            let i = builtin.symbol.index();
            assert!(system::is_reserved(builtin.symbol), "{builtin:?}");
            registry.kinds[i] = builtin.function.map_or(Kind::Inert, Kind::Function);
            registry.values[i] = builtin.value;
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

    /// The message `symbol::tag` registered under `symbol` itself.
    pub(crate) fn own_message(&self, symbol: SymbolId, tag: &str) -> Option<&'static MessageText> {
        self.messages.get(&(symbol, tag)).copied()
    }

    /// The value of the built-in variable `id`, if it is one.
    pub(crate) fn value(&self, id: SymbolId) -> Option<Value> {
        self.values.get(id.index()).copied().flatten()
    }

    /// The attributes the reserved names start with, by symbol index.
    pub(crate) fn attributes(&self) -> &[Attributes] {
        &self.attributes
    }

    /// The message `symbol::tag`, or `General::tag`.
    pub(crate) fn message(&self, symbol: SymbolId, tag: &str) -> Option<&'static MessageText> {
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

/// The `Failure` of `e`, a call of a built-in function for arguments it
/// has no value for yet: ``Sin[1.5`30]`` before Phase 3's big reals.
pub(crate) fn unavailable_call(e: &Expr) -> Failure {
    Failure::new(system::General, "unavail", [e.clone()])
}

#[cfg(test)]
mod tests;
