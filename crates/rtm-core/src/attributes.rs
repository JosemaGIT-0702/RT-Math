// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Symbol attributes (RFC 0001, "Symbols").
//!
//! The core only defines the types. Which symbol has which attributes is
//! stored per session by the evaluator (`rtm-eval`), so that
//! `SetAttributes[f, Listable]` in one session does not change `f` in
//! another.

use core::fmt;
use core::ops::{BitAnd, BitOr, Sub};

use crate::symbol::SymbolId;
use crate::system;

#[cfg(test)]
mod tests;

/// One attribute, such as `Orderless`.
///
/// The variants are in alphabetical order, the order in which Mathematica's
/// `Attributes[f]` lists them, and [`Attributes::iter`] follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Attribute {
    /// Mathematical constant: `D` treats it as independent of everything.
    Constant,
    /// Associative: nested calls flatten, `f[a, f[b]]` → `f[a, b]`.
    Flat,
    /// No argument is evaluated.
    HoldAll,
    /// No argument is evaluated or otherwise touched (no `Sequence`
    /// splicing, no up-values).
    HoldAllComplete,
    /// The first argument is not evaluated.
    HoldFirst,
    /// All arguments but the first are not evaluated.
    HoldRest,
    /// Threads over lists: `f[{a, b}]` → `{f[a], f[b]}`.
    Listable,
    /// Attributes can no longer be changed.
    Locked,
    /// Numeric when all its arguments are.
    NumericFunction,
    /// `f[a]` matches a pattern as `a` would.
    OneIdentity,
    /// Commutative: arguments are sorted into the canonical order.
    Orderless,
    /// Definitions cannot be changed.
    Protected,
    /// Definitions cannot be read.
    ReadProtected,
    /// `Sequence` arguments are not spliced.
    SequenceHold,
    /// A temporary symbol, such as one made by `Module`. Mirrors the
    /// symbol's creation flag ([`SymbolId::is_temporary`]).
    Temporary,
}

/// A set of [`Attribute`]s, stored as a bit set (4 bytes, `Copy`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Attributes(u32);

impl Attribute {
    /// Every attribute, in alphabetical order.
    pub const ALL: [Attribute; 15] = [
        Attribute::Constant,
        Attribute::Flat,
        Attribute::HoldAll,
        Attribute::HoldAllComplete,
        Attribute::HoldFirst,
        Attribute::HoldRest,
        Attribute::Listable,
        Attribute::Locked,
        Attribute::NumericFunction,
        Attribute::OneIdentity,
        Attribute::Orderless,
        Attribute::Protected,
        Attribute::ReadProtected,
        Attribute::SequenceHold,
        Attribute::Temporary,
    ];

    /// The ``System` `` symbol naming the attribute, as in
    /// `SetAttributes[f, Orderless]`.
    pub fn symbol(self) -> SymbolId {
        match self {
            Attribute::Constant => system::Constant,
            Attribute::Flat => system::Flat,
            Attribute::HoldAll => system::HoldAll,
            Attribute::HoldAllComplete => system::HoldAllComplete,
            Attribute::HoldFirst => system::HoldFirst,
            Attribute::HoldRest => system::HoldRest,
            Attribute::Listable => system::Listable,
            Attribute::Locked => system::Locked,
            Attribute::NumericFunction => system::NumericFunction,
            Attribute::OneIdentity => system::OneIdentity,
            Attribute::Orderless => system::Orderless,
            Attribute::Protected => system::Protected,
            Attribute::ReadProtected => system::ReadProtected,
            Attribute::SequenceHold => system::SequenceHold,
            Attribute::Temporary => system::Temporary,
        }
    }

    /// The attribute a symbol names, if it names one.
    pub fn from_symbol(id: SymbolId) -> Option<Attribute> {
        Attribute::ALL.into_iter().find(|a| a.symbol() == id)
    }

    const fn bit(self) -> u32 {
        1 << self as u32
    }
}

impl Attributes {
    /// No attributes.
    pub const EMPTY: Attributes = Attributes(0);

    /// The set with these attributes, usable in constants:
    /// `Attributes::of(&[Attribute::Flat, Attribute::Orderless])`.
    pub const fn of(attributes: &[Attribute]) -> Attributes {
        let mut bits = 0;
        let mut i = 0;
        while i < attributes.len() {
            bits |= attributes[i].bit();
            i += 1;
        }
        Attributes(bits)
    }

    /// Whether the set has `attribute`.
    pub const fn contains(self, attribute: Attribute) -> bool {
        self.0 & attribute.bit() != 0
    }

    /// Whether the set is empty.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The number of attributes in the set.
    pub const fn len(self) -> usize {
        self.0.count_ones() as usize
    }

    /// Adds `attribute`.
    pub fn insert(&mut self, attribute: Attribute) {
        self.0 |= attribute.bit();
    }

    /// Removes `attribute`.
    pub fn remove(&mut self, attribute: Attribute) {
        self.0 &= !attribute.bit();
    }

    /// The attributes in alphabetical order, as `Attributes[f]` lists them.
    pub fn iter(self) -> impl Iterator<Item = Attribute> {
        Attribute::ALL
            .into_iter()
            .filter(move |&a| self.contains(a))
    }
}

impl From<Attribute> for Attributes {
    fn from(attribute: Attribute) -> Attributes {
        Attributes(attribute.bit())
    }
}

impl FromIterator<Attribute> for Attributes {
    fn from_iter<I: IntoIterator<Item = Attribute>>(iter: I) -> Attributes {
        let mut set = Attributes::EMPTY;
        for attribute in iter {
            set.insert(attribute);
        }
        set
    }
}

impl BitOr for Attributes {
    type Output = Attributes;

    /// Union.
    fn bitor(self, other: Attributes) -> Attributes {
        Attributes(self.0 | other.0)
    }
}

impl BitAnd for Attributes {
    type Output = Attributes;

    /// Intersection.
    fn bitand(self, other: Attributes) -> Attributes {
        Attributes(self.0 & other.0)
    }
}

impl Sub for Attributes {
    type Output = Attributes;

    /// Difference: the attributes of `self` that are not in `other`.
    fn sub(self, other: Attributes) -> Attributes {
        Attributes(self.0 & !other.0)
    }
}

/// Lists the attributes like Mathematica: `{Flat, Orderless}`.
impl fmt::Debug for Attributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("{")?;
        for (i, attribute) in self.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{attribute:?}")?;
        }
        f.write_str("}")
    }
}
