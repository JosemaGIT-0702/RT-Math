// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! ``System` `` symbols: the reserved names, and constants with fixed ids
//! so code can compare against them instead of looking names up: `head ==
//! system::Plus`.
//!
//! # Reserved names
//!
//! RT-Math reserves every plain name of Mathematica's ``System` `` context
//! (RFC 0007, "Built-in names"), apart from `C` and `K` (RFC 0002,
//! deviation 7): about 7800 names, kept one per line in `system/names.txt`.
//! The symbol table interns them all when it starts, so `Integrate` reads
//! as ``System`Integrate`` even before RT-Math implements it, and user code
//! cannot take a name that RT-Math defines later. What a name does is the
//! evaluator's business: one not implemented yet is `Protected` and
//! calling it gives a `Failure`.
//!
//! # Constants
//!
//! Each constant is named exactly like its symbol (`system::ReplaceAll` is
//! ``System`ReplaceAll``), so there is no second spelling to keep in sync,
//! except that a `$` in a name, which Rust does not allow, is spelled
//! `Dollar` (`system::DollarAborted` is ``System`$Aborted``).
//! Use them qualified, `system::Integer`, not through a glob import, since
//! names such as `Integer` and `String` would clash with types.
//!
//! The constants are what the core, the parser and the printers need; every
//! one is also a reserved name. Ids never reach disk, so the list can grow
//! or be reordered freely between versions.

#![allow(non_upper_case_globals)]

use crate::symbol::SymbolId;

macro_rules! system_symbols {
    ($($name:ident $(= $text:literal)?),* $(,)?) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms, dead_code)]
        #[repr(u32)]
        enum Index { $($name),* }

        $(
            #[doc = concat!("``System`", short_name!($name $(, $text)?), "``")]
            pub const $name: SymbolId = SymbolId::from_index(Index::$name as u32);
        )*

        /// Full names in id order; the symbol table interns them first.
        pub(crate) const NAMES: &[&str] =
            &[$(concat!("System`", short_name!($name $(, $text)?))),*];
    };
}

/// The short name of a constant: its own, or the one written after it.
macro_rules! short_name {
    ($name:ident) => {
        stringify!($name)
    };
    ($name:ident, $text:literal) => {
        $text
    };
}

/// The reserved names: short names, one per line, with `#` comment lines.
const RESERVED: &str = include_str!("system/names.txt");

/// The reserved ``System` `` symbols, the constants first. They are interned
/// before any other symbol, so they are the ids from 0 up, and
/// [`is_reserved`] is a comparison.
pub fn reserved_ids() -> impl ExactSizeIterator<Item = SymbolId> {
    (0..crate::symbol::reserved_count())
        .map(|i| SymbolId::from_index(u32::try_from(i).expect("a few thousand names")))
}

/// Whether `id` is a reserved ``System` `` symbol.
pub fn is_reserved(id: SymbolId) -> bool {
    id.index() < crate::symbol::reserved_count()
}

/// The short names of the reserved ``System` `` symbols, in byte order.
pub(crate) fn reserved() -> impl Iterator<Item = &'static str> {
    RESERVED
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

system_symbols! {
    // Heads of atoms, as `Head` returns them.
    Symbol, Integer, Rational, Real, String, Complex,

    // Structure and evaluation control.
    List, Sequence, Null, CompoundExpression, Hold, HoldForm, HoldComplete,
    HoldPattern, Unevaluated, Evaluate, Failure, Association,

    // Arithmetic.
    Plus, Times, Power, Dot, NonCommutativeMultiply, Factorial, Factorial2,
    StringJoin, D, Derivative, Sqrt, Increment, Decrement, PreIncrement, PreDecrement,

    // Constants.
    True, False, Pi, E, I, Infinity, DirectedInfinity,

    // Comparison and logic.
    Equal, Unequal, Less, LessEqual, Greater, GreaterEqual, SameQ, UnsameQ,
    Inequality, And, Or, Not, Element,

    // Rules and assignments.
    Rule, RuleDelayed, TwoWayRule, Set, SetDelayed, Unset, UpSet, UpSetDelayed, TagSet,
    TagSetDelayed, TagUnset, ReplaceAll, ReplaceRepeated, AddTo, SubtractFrom,
    TimesBy, DivideBy, ApplyTo,

    // Patterns.
    Blank, BlankSequence, BlankNullSequence, Pattern, Optional, Condition,
    PatternTest, Alternatives, Repeated, RepeatedNull, Except, Verbatim,
    PatternSequence, OrderlessPatternSequence, KeyValuePattern, Longest,
    Shortest, Default, StringExpression,

    // Scoping.
    Module, With, Block, Compile, DollarModuleNumber = "$ModuleNumber",

    // Contexts.
    Begin, End, BeginPackage, EndPackage, Context, DollarContext = "$Context",
    DollarContextPath = "$ContextPath",

    // Functions and parts.
    Function, Slot, SlotSequence, Map, MapAll, Apply, MapApply, Composition,
    RightComposition, Part, Span, All, Out, MessageName, General, Get, Put, PutAppend,

    // Output forms and the session (the REPL recognizes these).
    FullForm, InputForm, TeXForm, Quit, Exit,

    // Evaluation (RFC 0007).
    DollarAborted = "$Aborted", DollarRecursionLimit = "$RecursionLimit",
    DollarIterationLimit = "$IterationLimit", Attributes, SetAttributes, ClearAttributes,
    Thread, Message, Syntax, DollarMessageList = "$MessageList",
    DollarMessageFailures = "$MessageFailures", DollarMatchStepLimit = "$MatchStepLimit",
    DollarMaxResultSize = "$MaxResultSize",
    Clear, ClearAll, Protect, Unprotect, OwnValues, DownValues, UpValues, SubValues,
    DefaultValues, Messages,
    Replace, ReplaceList, MaxIterations, Heads, Warning, Key, MatchQ, Cases, Position, Count,
    FreeQ, MemberQ, DeleteCases,

    // Arithmetic (RFC 0007, step 8).
    Minus, Subtract, Divide, ComplexInfinity, Indeterminate,

    // Ordering (RFC 0001, "Canonical order"; RFC 0007, step 8c).
    Sort, OrderedQ, Order,

    // Expansion (RFC 0007, step 8d).
    Expand, Modulus, Trig, Xor, Nand, Nor, Implies,

    // Elementary functions (RFC 0007, step 8e).
    Exp, Log, Sin, Cos, Tan, N, NumericQ, MachinePrecision,

    // Attributes (RFC 0001, "Symbols").
    Flat, Orderless, OneIdentity, Listable, HoldFirst, HoldRest, HoldAll,
    HoldAllComplete, SequenceHold, NumericFunction, Protected, Locked,
    ReadProtected, Constant, Temporary,
}
