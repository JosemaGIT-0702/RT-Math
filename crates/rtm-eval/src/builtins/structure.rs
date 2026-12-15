// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Symbols that stand for themselves: their calls stay as they are, held
//! where Mathematica holds them. Lists, holding wrappers, rules, patterns,
//! failures, the heads of atoms and the logical constants.

use rtm_core::Attribute::{
    HoldAll, HoldAllComplete, HoldFirst, HoldRest, Locked, Orderless, Protected, ReadProtected,
    SequenceHold,
};
use rtm_core::{Attribute, SymbolId, system};

use super::Builtin;

/// A symbol whose calls stay as they are.
const fn inert(symbol: SymbolId, attributes: &'static [Attribute]) -> Builtin {
    Builtin {
        symbol,
        attributes,
        messages: &[],
        function: None,
        value: None,
    }
}

/// Their attributes are Mathematica 15's (`NHoldAll`, which RT-Math does
/// not have yet, left out).
pub(super) const BUILTINS: &[Builtin] = &[
    // Structure.
    inert(system::List, &[Locked, Protected]),
    inert(system::Sequence, &[Protected]),
    inert(system::Hold, &[HoldAll, Protected]),
    inert(system::HoldForm, &[HoldAll, Protected]),
    inert(system::HoldComplete, &[HoldAllComplete, Protected]),
    inert(system::HoldPattern, &[HoldAll, Protected]),
    inert(system::Unevaluated, &[HoldAllComplete, Protected]),
    inert(system::Rule, &[Protected, SequenceHold]),
    inert(system::RuleDelayed, &[HoldRest, Protected, SequenceHold]),
    inert(system::Failure, &[Protected, ReadProtected]),
    // RT-Math's own: how a warning is logged.
    inert(system::Warning, &[Protected, ReadProtected]),
    inert(system::General, &[Protected]),
    // Patterns.
    inert(system::Blank, &[Protected]),
    inert(system::BlankSequence, &[Protected]),
    inert(system::BlankNullSequence, &[Protected]),
    inert(system::Pattern, &[HoldFirst, Protected]),
    inert(system::Optional, &[Protected]),
    inert(system::Condition, &[HoldAll, Protected]),
    inert(system::PatternTest, &[HoldRest, Protected]),
    inert(system::Alternatives, &[Protected]),
    inert(system::Repeated, &[Protected]),
    inert(system::RepeatedNull, &[Protected]),
    inert(system::Except, &[Protected]),
    inert(system::Verbatim, &[Protected]),
    inert(system::PatternSequence, &[Protected]),
    inert(system::OrderlessPatternSequence, &[Orderless, Protected]),
    inert(system::KeyValuePattern, &[Protected]),
    inert(system::Longest, &[Protected]),
    inert(system::Shortest, &[Protected]),
    // Functions, until they apply (later in Phase 2).
    inert(system::Function, &[HoldAll, Protected]),
    inert(system::Slot, &[Protected]),
    inert(system::SlotSequence, &[Protected]),
    // Heads of atoms whose calls stay.
    inert(system::Integer, &[Protected]),
    inert(system::Real, &[Protected]),
    inert(system::String, &[Protected]),
    // Constants.
    inert(system::Null, &[Protected]),
    inert(system::True, &[Locked, Protected]),
    inert(system::False, &[Locked, Protected]),
];
