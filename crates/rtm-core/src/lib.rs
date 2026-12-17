// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expressions, symbols, attributes and the canonical order.
//!
//! This is the data layer of RT-Math. Every value is an expression: an atom
//! (symbol, number, string or association) or a normal expression
//! `head[arg1, ...]`.
//! This crate builds, reads, compares, hashes and orders them; it does not
//! evaluate, parse or print them. The design is RFC 0001 ("Expression
//! representation"); numbers come from `rtm-num`.
//!
//! # The types
//!
//! | Type | What it is |
//! |---|---|
//! | [`Expr`] | an expression: immutable, 8 bytes, cheap to clone, shared between threads |
//! | [`ExprKind`] | a borrowed view of an expression, for `match` |
//! | [`Association`] | an association's rules, with lookups by key |
//! | [`SymbolId`] | a symbol: a 4-byte id in the global symbol table |
//! | [`SymbolName`] | a symbol's full name, split into context and short name |
//! | [`system`] | the reserved ``System` `` names, and constants with fixed ids: `system::Plus`, `system::List`, … |
//! | [`Attribute`], [`Attributes`] | `Orderless`, `HoldAll`, …, and sets of them |
//! | [`EvalStamp`] | the evaluator's "already evaluated under these definitions" mark |
//!
//! ```
//! use rtm_core::{Attribute, Attributes, Expr, ExprKind, SymbolId, system};
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let x = Expr::symbol(SymbolId::intern("Global`x")?);
//! let y = Expr::symbol(SymbolId::intern("Global`y")?);
//!
//! // 2 y + x, stored as given: sorting the arguments of Plus is the
//! // evaluator's job, since Orderless is an attribute of a session.
//! let two_y = Expr::normal(system::Times, [Expr::from(2), y.clone()]);
//! let mut terms = vec![two_y, x.clone()];
//!
//! // The canonical order puts symbols before normal expressions.
//! terms.sort();
//! let sum = Expr::normal(system::Plus, terms);
//! assert_eq!(format!("{sum:?}"), "Plus[x, Times[2, y]]");
//!
//! // Reading it back.
//! assert!(sum.has_head(system::Plus));
//! match sum.args()[1].kind() {
//!     ExprKind::Normal { head, args } => {
//!         assert!(head.is_symbol(system::Times));
//!         assert_eq!(args[0], Expr::from(2));
//!     }
//!     _ => unreachable!(),
//! }
//!
//! // == compares structure (SameQ): equal when built the same way.
//! let again = Expr::normal(system::Times, [Expr::from(2), y]);
//! assert_eq!(sum, Expr::normal(system::Plus, [x.clone(), again]));
//!
//! // x_ is a pattern; the sum is not.
//! let x_ = Expr::normal(system::Pattern, [x, Expr::normal(system::Blank, [])]);
//! assert!(x_.contains_pattern() && !sum.contains_pattern());
//!
//! // Attributes are plain sets; the evaluator keeps one per symbol and session.
//! let plus = Attributes::of(&[Attribute::Flat, Attribute::OneIdentity, Attribute::Orderless]);
//! assert_eq!(format!("{plus:?}"), "{Flat, OneIdentity, Orderless}");
//! assert_eq!(Attribute::from_symbol(system::Listable), Some(Attribute::Listable));
//! # Ok(())
//! # }
//! ```
//!
//! # Symbols
//!
//! A symbol is interned once in a global table, by its **full name**:
//! ``Global`x``, ``Package`Private`f``. Each context and the short name
//! start with a letter or `$` and contain letters (any script, such as `α`),
//! digits and `$`. The table never guesses a context: turning `x` into
//! ``Global`x`` with `$Context` and `$ContextPath` is the parser's and
//! evaluator's job.
//!
//! The table starts with every **reserved name** in it: all plain names of
//! Mathematica's ``System` `` context but `C` and `K`, about 7800 (see
//! [`system`]). So `Integrate` resolves to ``System`Integrate`` before
//! RT-Math implements it, and user code cannot take the name. Starting the
//! table takes about 2 ms.
//!
//! The table holds only names, ids and whether a symbol was created as
//! temporary (for `Module`). Ids depend on the order in which symbols were
//! created, so nothing that is shown or stored uses them: symbols are
//! compared, hashed and written to disk by name. Ordinary symbols are never
//! freed. The table counts the expression nodes of each temporary symbol
//! ([`SymbolId::node_count`]), so that the evaluator can free one nothing
//! refers to any more ([`SymbolId::release`]) and give its id to the next
//! temporary symbol.
//!
//! # Expressions
//!
//! [`Expr`] is immutable; transformations build new expressions that share
//! unchanged parts. Guarantees:
//!
//! - **`==` is structural identity**, Mathematica's `SameQ`: `1`, `1.` and
//!   ``1.`30`` are three different expressions. Mathematical equality is the
//!   evaluator's job.
//! - **Hashing is O(1)**: a normal expression stores its hash, computed when
//!   it is built, so `==` on different expressions usually answers at once.
//!   The hash has no random seed, so it is the same on every run; it is never
//!   stored or shown, and may change between versions.
//! - **Depth is limited by memory, not the call stack**: comparing recurses
//!   at most 64 levels and continues in a loop, and dropping uses a loop.
//! - **Flags** known at construction: [`Expr::contains_pattern`] tells the
//!   pattern matcher when a plain `==` is enough, and
//!   [`Expr::pattern_construct`] which construct a node is, without
//!   comparing its head with each.
//! - **The evaluation stamp** ([`Expr::mark_evaluated`]) is the only part of
//!   a node that changes after construction, and it never affects `==`, the
//!   hash or the order.
//!
//! `Expr` is `Send` and `Sync`. Its `Debug` output is `FullForm` with short
//! symbol names (`Plus[x, Times[2, y]]`); real printing lives in `rtm-lang`.
//!
//! # The canonical order
//!
//! `Ord for Expr` is the order in which the evaluator stores the arguments
//! of `Orderless` heads such as `Plus`:
//!
//! 1. numbers, then strings, then symbols, then normal expressions;
//! 2. numbers by value, and for equal values exact first, then machine
//!    reals, then big reals by precision: `1/2 < 0.5 < 1 < 1. < 1.`30`;
//! 3. strings byte by byte;
//! 4. symbols by short name, then context, byte by byte;
//! 5. normal expressions by head, then arguments left to right, with a
//!    prefix first: `f[a] < f[a, b] < f[b] < g[a]`;
//! 6. an association as the normal expression `Association[rule, ...]` with
//!    the same rules, which comes just before it.
//!
//! It is total, agrees with `==`, never looks at hashes, ids or addresses,
//! and is the same on every run and platform. It changes only in a major
//! version. It is **not** the order of `Sort`, which uses a separate user
//! order, and printers may show terms in yet another order.
//!
//! # What the evaluator does instead
//!
//! The core stores structure; meaning belongs to a session in `rtm-eval`:
//!
//! - sorting `Orderless` arguments, flattening `Flat` heads, splicing
//!   `Sequence`;
//! - which symbol has which attributes and definitions (per session, so two
//!   sessions in one process stay independent);
//! - `Head` of atoms (`Head[3]` is `Integer`; [`Expr::head`] is `None`);
//! - resolving short names to full names;
//! - turning undefined numeric results into `Failure[...]`.
//!
//! # Differences from Mathematica
//!
//! - **The canonical order is RT-Math's own** (RFC 0001), so stored and
//!   default printed term order differ from Mathematica's: names compare
//!   byte by byte, uppercase first (`2 + A + B + E + Pi + a + b + x` where
//!   Mathematica has `2 + a + A + b + B + E + Pi + x`), and argument lists
//!   compare before their lengths (`f[a] < f[a, b] < f[b]` where Mathematica
//!   has `f[a] < f[b] < f[a, b]`). `Sort` will follow a separate user order
//!   close to Mathematica's.
//! - **A temporary symbol is always new**: if the name `Module` wants
//!   (``x$12``) already exists, [`SymbolId::intern_temporary`] refuses it
//!   and `Module` takes the next number, where Mathematica silently reuses
//!   the existing symbol.
//!
//! # Not yet
//!
//! - Deciding when to free a temporary symbol: the evaluator's, with
//!   `Module`.
//! - A random hash seed, once RT-Math reads untrusted input (public servers,
//!   remote registries).
//! - Arguments stored inside the node, one allocation per normal
//!   expression: Phase 4, with the flat term representation, if the
//!   benchmarks then call for it (symbols and small integers stay nodes:
//!   measured in Phase 2, they are a small share of what evaluation makes).
//! - A symbol table that scales with many threads interning at once (it uses
//!   one read-write lock).
//! - Packed arrays, lists of machine numbers stored as one array: Phase 3
//!   (RFC 0001, "Packed arrays"), with an argument access that replaces
//!   [`Expr::args`]'s slice.
//!
//! # Performance
//!
//! `cargo bench -p rtm-core` measures the symbol table, building, and a
//! 100 000-term sum `c x^k y_j` (Apple Silicon, release build): building it
//! takes 6.2 ms and 432 bytes per term; `==` on two equal copies 2.4 ms and
//! on two different ones 2 ns; a hash set of the terms 2.7 ms; sorting the
//! terms 34 ms without allocating. `Arc` costs nothing measurable over `Rc`.
//! A node is 48 bytes: a normal expression keeps its head apart from its
//! array of arguments, so that a vector of arguments becomes the array
//! without a copy (with the reference counts, 64 bytes, which the
//! allocator would round 56 up to anyway).
//!
//! An association of 100 000 string keys is built in 5.2 ms, and looking up
//! every key takes 1.9 ms; Mathematica 15 takes 14.8 ms and 7.1 ms (one
//! `Lookup` of all the keys), with its evaluator around the same work.
//! Associations of up to 8 rules, which look keys up by scanning, are built
//! in 70 ns for 4 rules (Mathematica: 470 ns).
//!
//! A node of a temporary symbol costs 6.4 ns to make, against 5.8 ns for an
//! ordinary one, since the table counts it. Creating a temporary symbol,
//! making and dropping a node of it and releasing it, which `Module` will do
//! for each local variable, takes 135 ns.

#![warn(missing_docs)]

mod attributes;
mod expr;
mod hash;
mod symbol;
pub mod system;
#[cfg(test)]
mod test_util;

pub use attributes::{Attribute, Attributes};
pub use expr::{Association, EvalStamp, Expr, ExprKind, NotARule};
pub use symbol::{ReleaseError, SymbolError, SymbolId, SymbolName};
