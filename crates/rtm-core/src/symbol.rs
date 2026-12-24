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
//! The reverse direction, id -> name, is lock-free for ordinary symbols,
//! because the canonical order compares symbol names all the time. Entries
//! live in chunks that double in size and are never moved, each slot a
//! `OnceLock` written once under the map's write lock, so reading one is a
//! single atomic load. A temporary symbol's name sits behind a lock of its
//! own in its slot, because a released id is given to a new temporary
//! symbol (RFC 0001, "Symbols").

use core::cmp::Ordering;
use core::fmt;
use core::ops::Deref;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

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

/// Why [`SymbolId::release`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReleaseError {
    /// The symbol is not temporary: ordinary symbols are never freed.
    NotTemporary,
    /// Expression nodes of the symbol still exist, this many.
    InUse(usize),
    /// The id was released already.
    Released,
}

impl fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReleaseError::NotTemporary => f.write_str("only temporary symbols can be released"),
            ReleaseError::InUse(n) => write!(f, "the symbol is still in {n} expression nodes"),
            ReleaseError::Released => f.write_str("the symbol was released already"),
        }
    }
}

impl std::error::Error for ReleaseError {}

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
    /// the creation flag that marks it `Temporary` in every session. It
    /// takes the id of a released temporary symbol if there is one (see
    /// [`release`](Self::release)).
    ///
    /// Fails with [`SymbolError::NameTaken`] if the name exists already, so
    /// the caller can pick another.
    pub fn intern_temporary(full_name: &str) -> Result<SymbolId, SymbolError> {
        TABLE.intern(full_name, true)
    }

    /// The symbol with this full name, if it exists. Never creates one.
    pub fn lookup(full_name: &str) -> Option<SymbolId> {
        TABLE.lookup(full_name)
    }

    /// Every symbol in the table, by id, without released ones.
    ///
    /// The list is the table as it was when called: symbols created while
    /// it is being walked are left out. For tools that list names, such as
    /// a REPL completing what is typed; temporary symbols are included
    /// (filter with [`SymbolId::is_temporary`]).
    pub fn all() -> impl Iterator<Item = SymbolId> {
        // Ids are dense and an entry is filled before its id is published,
        // so every id below the length has its entry.
        let len = TABLE.read().len;
        (0..len).map(SymbolId).filter(|id| !id.is_released())
    }

    /// The symbol's full name. A released id keeps its last name until it
    /// is reused.
    pub fn name(self) -> SymbolName {
        let info = TABLE.entry(self).info();
        SymbolName {
            full: Arc::clone(&info.name),
            context_len: info.context_len,
        }
    }

    /// Whether the symbol was created by [`SymbolId::intern_temporary`].
    pub fn is_temporary(self) -> bool {
        matches!(TABLE.entry(self), Entry::Temporary(_))
    }

    /// How many expression nodes of this temporary symbol exist; `None`
    /// for an ordinary symbol, whose nodes are not counted, and for a
    /// released id.
    ///
    /// The evaluator compares it with the nodes it finds in temporary
    /// symbols' definitions, with [`Expr::ref_count`](crate::Expr::ref_count),
    /// to find temporary symbols nothing else refers to (RFC 0007,
    /// "Scoping and contexts").
    pub fn node_count(self) -> Option<usize> {
        match TABLE.entry(self) {
            Entry::Temporary(t) => Some(t.nodes.load(Acquire)).filter(|&n| n != RELEASED),
            Entry::Ordinary(_) => None,
        }
    }

    /// Frees a temporary symbol that no expression node refers to any more:
    /// its name is forgotten (interning it again makes a new symbol) and
    /// its id goes to a later [`intern_temporary`](Self::intern_temporary)
    /// (RFC 0001, "Symbols").
    ///
    /// The id must not be used after that, for it will name another
    /// symbol: whoever releases it drops every copy of the id it keeps
    /// outside expressions first, such as a session's definitions. Data
    /// that other sessions keep under the id without a node, such as
    /// attributes, is told apart by [`generation`](Self::generation).
    /// Building an expression from a released id panics.
    ///
    /// # Errors
    ///
    /// [`ReleaseError`] if the symbol is not temporary, still has nodes, or
    /// was released already.
    pub fn release(self) -> Result<(), ReleaseError> {
        TABLE.release(self)
    }

    /// How many times this id was released: data kept under a temporary
    /// symbol's id with an older generation belongs to an earlier symbol.
    /// Always 0 for an ordinary symbol.
    pub fn generation(self) -> u32 {
        match TABLE.entry(self) {
            Entry::Temporary(t) => t.generation.load(Relaxed),
            Entry::Ordinary(_) => 0,
        }
    }

    fn is_released(self) -> bool {
        matches!(TABLE.entry(self), Entry::Temporary(t) if t.nodes.load(Relaxed) == RELEASED)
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
    #[inline]
    pub fn cmp_by_name(self, other: SymbolId) -> Ordering {
        if self == other {
            Ordering::Equal
        } else {
            self.cmp_names(other)
        }
    }

    /// [`cmp_by_name`](Self::cmp_by_name) for different symbols. Kept out
    /// of line, so that the canonical order's loop, where most symbols
    /// compared are equal or differ in their order keys, stays small.
    #[inline(never)]
    fn cmp_names(self, other: SymbolId) -> Ordering {
        match (TABLE.entry(self), TABLE.entry(other)) {
            // Most symbols are ordinary: no locks to take.
            (Entry::Ordinary(a), Entry::Ordinary(b)) => a.cmp_name(b),
            (a, b) => a.info().cmp_name(&b.info()),
        }
    }

    /// For a new expression node of the symbol: its order key
    /// ([`name_key`]) and structural hash, which the node keeps so that
    /// comparing and hashing symbols need not read the table, and whether
    /// it is temporary. A temporary symbol counts the node; the node calls
    /// [`drop_node`](Self::drop_node) when it goes.
    ///
    /// # Panics
    ///
    /// If the id was released.
    pub(crate) fn new_node(self) -> (u64, u64, bool) {
        match TABLE.entry(self) {
            Entry::Ordinary(info) => (info.key, info.hash, false),
            Entry::Temporary(t) => {
                let counted = t
                    .nodes
                    .try_update(Acquire, Relaxed, |n| (n < RELEASED - 1).then(|| n + 1));
                assert!(counted.is_ok(), "{self:?} used after it was released");
                (t.key.load(Relaxed), t.hash.load(Relaxed), true)
            }
        }
    }

    /// An expression node of this temporary symbol is gone.
    pub(crate) fn drop_node(self) {
        if let Entry::Temporary(t) = TABLE.entry(self) {
            t.nodes.fetch_sub(1, Release);
        }
    }

    /// Builds an id from a raw index. Only for ids the table hands out.
    pub(crate) const fn from_index(index: u32) -> SymbolId {
        SymbolId(index)
    }
}

impl fmt::Debug for SymbolId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SymbolId({} = {})",
            self.0,
            TABLE.entry(*self).info().name
        )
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

/// What the table knows of a symbol besides its id. Fixed for an ordinary
/// symbol; replaced when a temporary symbol's id is reused.
struct Info {
    name: Arc<str>,
    context_len: usize,
    /// Structural hash of the symbol, from its name, so it does not depend
    /// on the order in which symbols were created.
    hash: u64,
    /// [`name_key`] of the short name.
    key: u64,
}

impl Info {
    fn new(full_name: &str, context_len: usize) -> Info {
        Info {
            name: Arc::from(full_name),
            context_len,
            hash: StableHasher::of(Tag::Symbol, full_name),
            key: name_key(&full_name[context_len..]),
        }
    }

    fn context(&self) -> &str {
        &self.name[..self.context_len]
    }

    fn short(&self) -> &str {
        &self.name[self.context_len..]
    }

    /// See [`SymbolId::cmp_by_name`].
    #[inline(always)]
    fn cmp_name(&self, other: &Info) -> Ordering {
        self.key.cmp(&other.key).then_with(|| {
            self.short()
                .cmp(other.short())
                .then_with(|| self.context().cmp(other.context()))
        })
    }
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

enum Entry {
    /// Read without a lock: it never changes.
    Ordinary(Info),
    /// Boxed, so that an ordinary symbol's slot stays as small as an
    /// [`Info`].
    Temporary(Box<Temporary>),
}

/// A temporary symbol's slot, which outlives the symbol: a released id is
/// given to the next temporary symbol, which replaces the [`Info`].
struct Temporary {
    info: RwLock<Info>,
    /// Copies of `info.key` and `info.hash`, so making a node takes no
    /// lock. Written before `nodes` leaves [`RELEASED`].
    key: AtomicU64,
    hash: AtomicU64,
    /// The expression nodes of the symbol, or [`RELEASED`].
    nodes: AtomicUsize,
    /// How many times the id was released.
    generation: AtomicU32,
}

/// [`Temporary::nodes`] of a released id.
const RELEASED: usize = usize::MAX;

/// An [`Info`] borrowed from the table: directly for an ordinary symbol,
/// under the read lock for a temporary one.
enum InfoRef<'a> {
    Fixed(&'a Info),
    Locked(RwLockReadGuard<'a, Info>),
}

impl Deref for InfoRef<'_> {
    type Target = Info;

    fn deref(&self) -> &Info {
        match self {
            InfoRef::Fixed(info) => info,
            InfoRef::Locked(guard) => guard,
        }
    }
}

impl Entry {
    fn info(&self) -> InfoRef<'_> {
        match self {
            Entry::Ordinary(info) => InfoRef::Fixed(info),
            Entry::Temporary(t) => {
                InfoRef::Locked(t.info.read().unwrap_or_else(PoisonError::into_inner))
            }
        }
    }
}

/// The name -> id map and the free ids, under one lock.
struct Names {
    ids: HashMap<Arc<str>, SymbolId>,
    /// The number of ids handed out, released ones included.
    len: u32,
    /// Released ids, for the next temporary symbols.
    free: Vec<SymbolId>,
}

struct Table {
    names: RwLock<Names>,
    chunks: [OnceLock<Box<[OnceLock<Entry>]>>; CHUNKS],
    /// How many reserved ``System` `` names there are: they have the ids
    /// below this.
    reserved: usize,
}

/// Chunk and offset of the slot for `index`.
fn locate(index: u32) -> (usize, usize) {
    let n = u64::from(index) + (1 << FIRST_BITS);
    let bit = u64::BITS - 1 - n.leading_zeros();
    ((bit - FIRST_BITS) as usize, (n - (1 << bit)) as usize)
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let mut table = Table {
        names: RwLock::new(Names {
            ids: HashMap::new(),
            len: 0,
            free: Vec::new(),
        }),
        chunks: [const { OnceLock::new() }; CHUNKS],
        reserved: 0,
    };
    // The constants first, so their ids match, then the other reserved
    // names, all under one lock in a map with room for them. A test checks
    // that every name is valid, so they skip validation here.
    const SYSTEM: &str = "System`";
    let mut names = table.write();
    names.ids.reserve(1 << 13);
    for (index, name) in crate::system::NAMES.iter().enumerate() {
        debug_assert!(validate(name) == Ok(SYSTEM.len()), "{name}");
        let id = table.insert(&mut names, name, SYSTEM.len(), false);
        assert_eq!(id.index(), index, "duplicate System` name {name}");
    }
    let mut full = String::from(SYSTEM);
    for short in crate::system::reserved() {
        full.truncate(SYSTEM.len());
        full.push_str(short);
        if !names.ids.contains_key(full.as_str()) {
            debug_assert!(validate(&full) == Ok(SYSTEM.len()), "{full}");
            table.insert(&mut names, &full, SYSTEM.len(), false);
        }
    }
    let reserved = names.len as usize;
    drop(names);
    table.reserved = reserved;
    table
});

/// How many reserved ``System` `` names there are: they have the ids
/// `0..reserved_count()`.
pub(crate) fn reserved_count() -> usize {
    TABLE.reserved
}

impl Table {
    // The lock only guards the map; every state it is held in is
    // consistent, so a poisoned lock is safe to use.
    fn read(&self) -> RwLockReadGuard<'_, Names> {
        self.names.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Names> {
        self.names.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn lookup(&self, full_name: &str) -> Option<SymbolId> {
        self.read().ids.get(full_name).copied()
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
        let context_len = validate(full_name)?;
        let mut names = self.write();
        if let Some(&id) = names.ids.get(full_name) {
            return existing(id);
        }
        if temporary && let Some(id) = names.free.pop() {
            return Ok(self.reuse(&mut names, id, full_name, context_len));
        }
        if names.len as usize >= MAX_SYMBOLS {
            return Err(SymbolError::TooManySymbols);
        }
        Ok(self.insert(&mut names, full_name, context_len, temporary))
    }

    /// Adds `full_name`, a valid name with a context of `context_len` bytes
    /// that is not in the map yet, under a new id. There must be room for
    /// another symbol.
    fn insert(
        &self,
        names: &mut Names,
        full_name: &str,
        context_len: usize,
        temporary: bool,
    ) -> SymbolId {
        let id = SymbolId(names.len);
        let info = Info::new(full_name, context_len);
        let name = Arc::clone(&info.name);
        // Fill the slot before the id is published through the map, so
        // anyone holding an id finds its entry.
        let (chunk, offset) = locate(id.0);
        let slots = self.chunks[chunk].get_or_init(|| {
            (0..1usize << (FIRST_BITS as usize + chunk))
                .map(|_| OnceLock::new())
                .collect()
        });
        let fresh = if temporary {
            Entry::Temporary(Box::new(Temporary {
                key: AtomicU64::new(info.key),
                hash: AtomicU64::new(info.hash),
                info: RwLock::new(info),
                nodes: AtomicUsize::new(0),
                generation: AtomicU32::new(0),
            }))
        } else {
            Entry::Ordinary(info)
        };
        assert!(
            slots[offset].set(fresh).is_ok(),
            "symbol slot written twice"
        );
        names.ids.insert(name, id);
        names.len += 1;
        id
    }

    /// Gives the released id `id` to the temporary symbol `full_name`.
    fn reuse(
        &self,
        names: &mut Names,
        id: SymbolId,
        full_name: &str,
        context_len: usize,
    ) -> SymbolId {
        let Entry::Temporary(t) = self.entry(id) else {
            unreachable!("only temporary ids are released");
        };
        let info = Info::new(full_name, context_len);
        let name = Arc::clone(&info.name);
        t.key.store(info.key, Relaxed);
        t.hash.store(info.hash, Relaxed);
        *t.info.write().unwrap_or_else(PoisonError::into_inner) = info;
        // Publishes the key and hash to whoever makes the first node.
        t.nodes.store(0, Release);
        names.ids.insert(name, id);
        id
    }

    /// See [`SymbolId::release`].
    fn release(&self, id: SymbolId) -> Result<(), ReleaseError> {
        let Entry::Temporary(t) = self.entry(id) else {
            return Err(ReleaseError::NotTemporary);
        };
        // Under the map's lock, so no one finds the name between the check
        // and its removal.
        let mut names = self.write();
        match t.nodes.compare_exchange(0, RELEASED, Acquire, Relaxed) {
            Ok(_) => {}
            Err(RELEASED) => return Err(ReleaseError::Released),
            Err(n) => return Err(ReleaseError::InUse(n)),
        }
        let info = t.info.read().unwrap_or_else(PoisonError::into_inner);
        names.ids.remove(&*info.name);
        drop(info);
        t.generation.fetch_add(1, Relaxed);
        names.free.push(id);
        Ok(())
    }

    fn entry(&self, id: SymbolId) -> &Entry {
        let (chunk, offset) = locate(id.0);
        self.chunks[chunk]
            .get()
            .and_then(|slots| slots[offset].get())
            .expect("SymbolId not from the symbol table")
    }
}
