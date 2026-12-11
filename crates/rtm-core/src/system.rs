// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! ``System` `` symbols with fixed ids, so code can compare against
//! constants instead of looking names up: `head == system::Plus`.
//!
//! Each constant is named exactly like its symbol (`system::ReplaceAll` is
//! ``System`ReplaceAll``), so there is no second spelling to keep in sync.
//! Use them qualified, `system::Integer`, not through a glob import, since
//! names such as `Integer` and `String` would clash with types.
//!
//! The list holds what the core, the parser and the printers need. Other
//! ``System` `` symbols are interned like any other symbol when first
//! used. Ids never reach disk, so the list can grow or be reordered freely
//! between versions.

#![allow(non_upper_case_globals)]

use crate::symbol::SymbolId;

macro_rules! system_symbols {
    ($($name:ident),* $(,)?) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms, dead_code)]
        #[repr(u32)]
        enum Index { $($name),* }

        $(
            #[doc = concat!("``System`", stringify!($name), "``")]
            pub const $name: SymbolId = SymbolId::from_index(Index::$name as u32);
        )*

        /// Full names in id order; the symbol table interns them first.
        pub(crate) const NAMES: &[&str] = &[$(concat!("System`", stringify!($name))),*];
    };
}

system_symbols! {
    // Heads of atoms, as `Head` returns them.
    Symbol, Integer, Rational, Real, String, Complex,

    // Structure and evaluation control.
    List, Sequence, Null, CompoundExpression, Hold, HoldForm, HoldComplete,
    HoldPattern, Unevaluated, Evaluate, Failure,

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
    PatternTest, Alternatives, Repeated, RepeatedNull, StringExpression,

    // Functions and parts.
    Function, Slot, SlotSequence, Map, MapAll, Apply, MapApply, Composition,
    RightComposition, Part, Span, All, Out, MessageName, Get, Put, PutAppend,

    // Output forms and the session (the REPL recognizes these).
    FullForm, InputForm, TeXForm, Quit, Exit,

    // Attributes (RFC 0001, "Symbols").
    Flat, Orderless, OneIdentity, Listable, HoldFirst, HoldRest, HoldAll,
    HoldAllComplete, SequenceHold, NumericFunction, Protected, Locked,
    ReadProtected, Constant, Temporary,
}
