// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Symbols and the global symbol table (RFC 0001, "Symbols").
//!
//! The table is global to the process and holds only what never changes the
//! meaning of a symbol: its full name, its id, and whether it was created as
//! a temporary symbol. Attributes and definitions live per session in the
//! evaluator.
//!
//! Layout: interning goes through a name -> id map behind a read-write lock.
//! The reverse direction, id -> name, is lock-free, because the canonical
//! order compares symbol names all the time. Entries live in chunks that
//! double in size and are never moved, each slot a `OnceLock` written once
//! under the map's write lock, so reading one is a single atomic load.

use core::cmp::Ordering;
use core::fmt;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock, PoisonError, RwLock};

use crate::hash::{StableHasher, Tag};

#[cfg(test)]
mod tests;

/// A symbol, as an index into the global symbol table.
///
/// Two symbols are equal exactly when their ids are, so equality and hashing
/// are integer operations. `SymbolId` deliberately has no `Ord`: ids depend
/// on the order in which symbols were created, and the canonical order
/// compares names instead (see [`SymbolId::cmp_by_name`]).
///
/// Ids are dense and start at 0, so the evaluator can keep per-session data
/// (attributes, definitions) in vectors indexed by [`SymbolId::index`]. They
/// are only meaningful inside one process and never reach disk (RFC 0001,
/// Q5).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SymbolId(u32);

/// The full name of a symbol, such as ``Global`x``, split into its context
/// (``Global` ``) and its short name (`x`).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SymbolName {
    full: Arc<str>,
    /// Byte length of the context, including its final backtick.
    context_len: usize,
}

/// Why a name cannot be interned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SymbolError {
    /// The name has no context, such as `x`. The table only holds full
    /// names; resolving a short name against `$Context` and `$ContextPath`
    /// is the parser's and evaluator's job.
    NoContext,
    /// A context or the short name is empty, such as ``Global` `` or
    /// ``A``x``.
    EmptyPart,
    /// A context or the short name starts with a digit, such as
    /// ``Global`1x``.
    StartsWithDigit,
    /// The name contains a character that cannot appear in a symbol name:
    /// only letters, digits and `$` can.
    InvalidCharacter,
    /// A temporary symbol was requested under a name that already exists.
    NameTaken,
    /// The table is full (about `2^32` symbols).
    TooManySymbols,
}

impl fmt::Display for SymbolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SymbolError::NoContext => "symbol name has no context",
            SymbolError::EmptyPart => "symbol name has an empty context or short name",
            SymbolError::StartsWithDigit => "symbol name part starts with a digit",
            SymbolError::InvalidCharacter => "symbol name contains an invalid character",
            SymbolError::NameTaken => "a symbol with this name already exists",
            SymbolError::TooManySymbols => "the symbol table is full",
        })
    }
}

impl std::error::Error for SymbolError {}

impl SymbolId {
    /// The symbol with this full name, created if it does not exist yet.
    ///
    /// The name must include its context, such as ``Global`x`` or
    /// ``Package`Private`f``. Each context and the short name must be
    /// nonempty, start with a letter or `$`, and contain only letters,
    /// digits and `$`. Letters include non-ASCII ones such as `α`.
    ///
    /// Interning a name that was created as a temporary symbol returns that
    /// symbol, as typing `x$12` in Mathematica does.
    pub fn intern(full_name: &str) -> Result<SymbolId, SymbolError> {
        TABLE.intern(full_name, false)
    }

    /// A new temporary symbol (such as `Module`'s ``Global`x$12``), with
    /// the creation flag that marks it `Temporary` in every session.
    ///
    /// Fails with [`SymbolError::NameTaken`] if the name exists already, so
    /// the caller can pick another. Until Phase 2, temporary symbols are not
    /// collected and their ids are never reused (RFC 0001, "Symbols").
    pub fn intern_temporary(full_name: &str) -> Result<SymbolId, SymbolError> {
        TABLE.intern(full_name, true)
    }

    /// The symbol with this full name, if it exists. Never creates one.
    pub fn lookup(full_name: &str) -> Option<SymbolId> {
        TABLE.lookup(full_name)
    }

    /// Every symbol in the table, in the order they were created.
    ///
    /// The list is the table as it was when called: symbols created while
    /// it is being walked are left out. For tools that list names, such as
    /// a REPL completing what is typed; temporary symbols are included
    /// (filter with [`SymbolId::is_temporary`]).
    pub fn all() -> impl ExactSizeIterator<Item = SymbolId> {
        let len = TABLE
            .ids
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len();
        // Ids are dense and an entry is filled before its id is published,
        // so every id below the length has its entry.
        (0..len as u32).map(SymbolId)
    }

    /// The symbol's full name.
    pub fn name(self) -> SymbolName {
        let entry = TABLE.entry(self);
        SymbolName {
            full: Arc::clone(&entry.name),
            context_len: entry.context_len,
        }
    }

    /// Whether the symbol was created by [`SymbolId::intern_temporary`].
    pub fn is_temporary(self) -> bool {
        TABLE.entry(self).temporary
    }

    /// The id as a dense index, starting at 0, for per-session tables.
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// Compares two symbols by name, as the canonical order does: short
    /// names first, then contexts, both byte by byte (Unicode code point
    /// order, so uppercase letters come before lowercase ones).
    ///
    /// Comparing short names first keeps symbols of different contexts
    /// together by name (``Global`a`` < ``System`Pi`` would otherwise
    /// depend on the context names). The order is total, because full names
    /// are unique, and it never looks at ids.
    pub fn cmp_by_name(self, other: SymbolId) -> Ordering {
        if self == other {
            return Ordering::Equal;
        }
        let (a, b) = (TABLE.entry(self), TABLE.entry(other));
        a.key.cmp(&b.key).then_with(|| {
            a.short()
                .cmp(b.short())
                .then_with(|| a.context().cmp(b.context()))
        })
    }

    /// The symbol's order key ([`name_key`]) and structural hash, computed
    /// when it was created. Expression nodes keep a copy, so comparing and
    /// hashing symbols need not read the table.
    pub(crate) fn key_and_hash(self) -> (u64, u64) {
        let entry = TABLE.entry(self);
        (entry.key, entry.hash)
    }

    /// Builds an id from a raw index. Only for ids the table hands out.
    pub(crate) const fn from_index(index: u32) -> SymbolId {
        SymbolId(index)
    }
}

impl fmt::Debug for SymbolId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SymbolId({} = {})", self.0, TABLE.entry(*self).name)
    }
}

impl SymbolName {
    /// The full name, such as ``Global`x``.
    pub fn as_str(&self) -> &str {
        &self.full
    }

    /// The context, with its final backtick, such as ``Global` ``.
    pub fn context(&self) -> &str {
        &self.full[..self.context_len]
    }

    /// The short name, such as `x`.
    pub fn short(&self) -> &str {
        &self.full[self.context_len..]
    }
}

impl AsRef<str> for SymbolName {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for SymbolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for SymbolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

/// Checks a full name and returns the byte length of its context.
fn validate(full_name: &str) -> Result<usize, SymbolError> {
    let context_len = match full_name.rfind('`') {
        Some(i) => i + 1,
        None => return Err(SymbolError::NoContext),
    };
    for part in full_name.split('`') {
        let mut chars = part.chars();
        let first = chars.next().ok_or(SymbolError::EmptyPart)?;
        if first.is_numeric() {
            return Err(SymbolError::StartsWithDigit);
        }
        let valid = |c: char| c.is_alphanumeric() || c == '$';
        if !valid(first) || !chars.all(valid) {
            return Err(SymbolError::InvalidCharacter);
        }
    }
    Ok(context_len)
}

// --- The table ---

/// Size of the first chunk is `2^FIRST_BITS`; chunk `c` holds `2^(FIRST_BITS + c)` slots.
const FIRST_BITS: u32 = 6;
/// Enough chunks to address every `u32` id.
const CHUNKS: usize = (u32::BITS + 1 - FIRST_BITS) as usize;
/// One past the largest id handed out, so every id has a slot.
const MAX_SYMBOLS: usize = u32::MAX as usize - (1 << FIRST_BITS);

struct Entry {
    name: Arc<str>,
    context_len: usize,
    temporary: bool,
    /// Structural hash of the symbol, from its name, so it does not depend
    /// on the order in which symbols were created.
    hash: u64,
    /// [`name_key`] of the short name.
    key: u64,
}

/// The first 8 bytes of a short name as a big-endian number, zero-padded.
///
/// Names never contain a zero byte, so comparing keys gives the same answer
/// as comparing the names byte by byte whenever the keys differ (`"ab"`
/// pads to `ab\0…` and sorts before `"abc"`). Only names that agree in
/// their first 8 bytes need the full comparison.
pub(crate) fn name_key(short: &str) -> u64 {
    let mut key = [0; 8];
    let n = short.len().min(8);
    key[..n].copy_from_slice(&short.as_bytes()[..n]);
    u64::from_be_bytes(key)
}

impl Entry {
    fn context(&self) -> &str {
        &self.name[..self.context_len]
    }

    fn short(&self) -> &str {
        &self.name[self.context_len..]
    }
}

struct Table {
    ids: RwLock<HashMap<Arc<str>, SymbolId>>,
    chunks: [OnceLock<Box<[OnceLock<Entry>]>>; CHUNKS],
}

/// Chunk and offset of the slot for `index`.
fn locate(index: u32) -> (usize, usize) {
    let n = u64::from(index) + (1 << FIRST_BITS);
    let bit = u64::BITS - 1 - n.leading_zeros();
    ((bit - FIRST_BITS) as usize, (n - (1 << bit)) as usize)
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let table = Table {
        ids: RwLock::new(HashMap::new()),
        chunks: [const { OnceLock::new() }; CHUNKS],
    };
    // The constants first, so their ids match, then the other reserved
    // names, all under one lock in a map with room for them. A test checks
    // that every name is valid, so they skip validation here.
    const SYSTEM: &str = "System`";
    let mut ids = table.ids.write().unwrap_or_else(PoisonError::into_inner);
    ids.reserve(1 << 13);
    for (index, name) in crate::system::NAMES.iter().enumerate() {
        debug_assert!(validate(name) == Ok(SYSTEM.len()), "{name}");
        let id = table.insert(&mut ids, name, SYSTEM.len(), false);
        assert_eq!(id.index(), index, "duplicate System` name {name}");
    }
    let mut full = String::from(SYSTEM);
    for short in crate::system::reserved() {
        full.truncate(SYSTEM.len());
        full.push_str(short);
        if !ids.contains_key(full.as_str()) {
            debug_assert!(validate(&full) == Ok(SYSTEM.len()), "{full}");
            table.insert(&mut ids, &full, SYSTEM.len(), false);
        }
    }
    drop(ids);
    table
});

impl Table {
    fn lookup(&self, full_name: &str) -> Option<SymbolId> {
        let ids = self.ids.read().unwrap_or_else(PoisonError::into_inner);
        ids.get(full_name).copied()
    }

    fn intern(&self, full_name: &str, temporary: bool) -> Result<SymbolId, SymbolError> {
        let existing = |id| {
            if temporary {
                Err(SymbolError::NameTaken)
            } else {
                Ok(id)
            }
        };
        // Fast path: most interning finds a symbol that exists.
        if let Some(id) = self.lookup(full_name) {
            return existing(id);
        }
        // The lock only guards the map; every state it is held in is
        // consistent, so a poisoned lock is safe to use.
        let mut ids = self.ids.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(&id) = ids.get(full_name) {
            return existing(id);
        }
        let context_len = validate(full_name)?;
        if ids.len() >= MAX_SYMBOLS {
            return Err(SymbolError::TooManySymbols);
        }
        Ok(self.insert(&mut ids, full_name, context_len, temporary))
    }

    /// Adds `full_name`, a valid name with a context of `context_len` bytes
    /// that is not in `ids` yet, holding the map's write lock. There must
    /// be room for another symbol.
    fn insert(
        &self,
        ids: &mut HashMap<Arc<str>, SymbolId>,
        full_name: &str,
        context_len: usize,
        temporary: bool,
    ) -> SymbolId {
        let index = ids.len();
        let id = SymbolId(index as u32);
        let name: Arc<str> = Arc::from(full_name);
        // Fill the slot before the id is published through the map, so
        // anyone holding an id finds its entry.
        let (chunk, offset) = locate(id.0);
        let slots = self.chunks[chunk].get_or_init(|| {
            (0..1usize << (FIRST_BITS as usize + chunk))
                .map(|_| OnceLock::new())
                .collect()
        });
        let fresh = Entry {
            name: Arc::clone(&name),
            context_len,
            temporary,
            hash: StableHasher::of(Tag::Symbol, full_name),
            key: name_key(&full_name[context_len..]),
        };
        assert!(
            slots[offset].set(fresh).is_ok(),
            "symbol slot written twice"
        );
        ids.insert(name, id);
        id
    }

    fn entry(&self, id: SymbolId) -> &Entry {
        let (chunk, offset) = locate(id.0);
        self.chunks[chunk]
            .get()
            .and_then(|slots| slots[offset].get())
            .expect("SymbolId not from the symbol table")
    }
}
