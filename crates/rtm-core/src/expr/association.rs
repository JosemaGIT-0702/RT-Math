// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Associations (RFC 0001, "The expression type"; RFC 0007,
//! "Associations").

use core::fmt;
use core::hash::{BuildHasherDefault, Hasher};
use std::collections::HashMap;
use std::sync::Arc;

use super::{Expr, Node, Normal};
use crate::system;

#[cfg(test)]
mod tests;

/// From this many rules an association keeps a hash index on its keys.
/// Below it, a lookup compares the keys one by one, which is as fast for
/// so few and saves the index's memory.
const INDEX_FROM: usize = 9;

/// Rule positions by key.
type Index = HashMap<Expr, usize, BuildHasherDefault<KeyHasher>>;

/// An association `<|key -> value, ...|>`, read through
/// [`ExprKind::Association`](super::ExprKind::Association) or
/// [`Expr::as_association`].
///
/// It is an atom, as in Mathematica, holding its rules (`Rule` or
/// `RuleDelayed`) in insertion order, each key once. Lookups by key take
/// constant time. Keys compare with `==`, structural identity
/// (Mathematica's `SameQ`), so `1` and `1.` are different keys.
///
/// An association hashes and orders exactly like the normal expression
/// `Association[rule, ...]` with the same rules (RFC 0001), so hashing and
/// the canonical order stay structural; the two are still different
/// expressions (`!=`), and the normal expression sorts first. Like that
/// expression, it depends on the order of its rules: `<|a -> 1, b -> 2|>`
/// and `<|b -> 2, a -> 1|>` are different, as in Mathematica.
pub struct Association {
    /// `Association`, then the rules: the items of the normal expression
    /// the association hashes and orders like.
    pub(super) normal: Normal,
    /// Rule positions by key, from [`INDEX_FROM`] rules on.
    index: Option<Index>,
}

/// An argument of [`Expr::association`] that is not a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotARule {
    /// Its position among the arguments, from 0.
    pub index: usize,
}

impl fmt::Display for NotARule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "argument {} of an association is not a rule",
            self.index + 1
        )
    }
}

impl std::error::Error for NotARule {}

impl Expr {
    /// The association with `rules`, in order: `<|a -> 1, b :> x|>`.
    ///
    /// Each rule is `Rule[key, value]` or `RuleDelayed[key, value]`. A key
    /// given again replaces the earlier rule in its place, as in
    /// Mathematica: `a -> 1, b -> 2, a :> 3` gives `<|a :> 3, b -> 2|>`.
    ///
    /// The rules are stored as given; evaluating keys and values, and
    /// reading lists of rules and other associations as arguments
    /// (`Association[{a -> 1}, <|b -> 2|>]`), is the evaluator's job.
    ///
    /// # Errors
    ///
    /// [`NotARule`] for the first argument that is not a rule with two
    /// arguments. Mathematica leaves such an `Association[...]`
    /// unevaluated.
    pub fn association(rules: impl IntoIterator<Item = Expr>) -> Result<Expr, NotARule> {
        let rules = rules.into_iter();
        let mut items = Vec::with_capacity(1 + rules.size_hint().0);
        items.push(Expr::symbol(system::Association));
        let mut index: Option<Index> = None;
        for (i, rule) in rules.enumerate() {
            let key = rule_key(&rule).ok_or(NotARule { index: i })?;
            let found = match &index {
                Some(index) => index.get(key).copied(),
                None => scan(&items[1..], key),
            };
            if let Some(position) = found {
                items[1 + position] = rule;
                continue;
            }
            if let Some(index) = &mut index {
                index.insert(key.clone(), items.len() - 1);
            }
            items.push(rule);
            // `items` holds the head and the rules.
            if index.is_none() && items.len() > INDEX_FROM {
                index = Some(build_index(&items[1..]));
            }
        }
        let association = Association {
            normal: Normal::new(items.into_boxed_slice()),
            index,
        };
        Ok(Expr(Arc::new(Node::Association(Box::new(association)))))
    }
}

impl Association {
    /// The rules, in order, each key once.
    pub fn rules(&self) -> &[Expr] {
        &self.normal.items[1..]
    }

    /// The number of rules, Mathematica's `Length`.
    pub fn len(&self) -> usize {
        self.normal.items.len() - 1
    }

    /// Whether there are no rules: `<||>`.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The position of the rule for `key` among [`rules`](Self::rules).
    pub fn position(&self, key: &Expr) -> Option<usize> {
        match &self.index {
            Some(index) => index.get(key).copied(),
            None => scan(self.rules(), key),
        }
    }

    /// The rule for `key`: `Rule[key, value]` or `RuleDelayed[key, value]`.
    pub fn get(&self, key: &Expr) -> Option<&Expr> {
        self.position(key).map(|i| &self.rules()[i])
    }

    /// The normal expression `Association[rule, ...]` with the same rules,
    /// as `FullForm` shows the association.
    pub fn to_normal(&self) -> Expr {
        Expr(Arc::new(Node::Normal(Normal {
            items: self.normal.items.clone(),
            hash: self.normal.hash,
            stamp: Default::default(),
        })))
    }

    /// An association with the given items and no index, for tests that
    /// build nodes by hand. Lookups then scan the rules.
    #[cfg(test)]
    pub(super) fn unindexed(normal: Normal) -> Association {
        Association {
            normal,
            index: None,
        }
    }
}

/// `Association[rule, ...]`, as `FullForm` with short names.
impl fmt::Debug for Association {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Association[")?;
        for (i, rule) in self.rules().iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{rule:?}")?;
        }
        f.write_str("]")
    }
}

/// The key of `rule`, if it is `Rule[key, value]` or
/// `RuleDelayed[key, value]`.
fn rule_key(rule: &Expr) -> Option<&Expr> {
    let is_rule = rule.has_head(system::Rule) || rule.has_head(system::RuleDelayed);
    match rule.args() {
        [key, _] if is_rule => Some(key),
        _ => None,
    }
}

/// The position of the rule for `key` among `rules`, comparing one by one.
fn scan(rules: &[Expr], key: &Expr) -> Option<usize> {
    rules.iter().position(|rule| rule.args()[0] == *key)
}

fn build_index(rules: &[Expr]) -> Index {
    let mut index = Index::with_capacity_and_hasher(rules.len() * 2, Default::default());
    for (i, rule) in rules.iter().enumerate() {
        index.insert(rule.args()[0].clone(), i);
    }
    index
}

/// Hashes a key by its structural hash, which `Expr` gives as one `u64`.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!("an expression hashes as one u64");
    }

    fn write_u64(&mut self, n: u64) {
        // Structural hashes keep flags in their top byte, which the table
        // reads first: mix every bit into the top ones.
        self.0 = (n ^ (n >> 32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}
