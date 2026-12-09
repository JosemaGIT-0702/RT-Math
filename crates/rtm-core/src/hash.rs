// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The hasher behind the structural hash (RFC 0001, "The expression type").
//!
//! It has no random seed, so an expression hashes to the same value on
//! every run, and hash-ordered internals can never make output differ
//! between runs. The canonical order never looks at hashes, so this
//! function can change freely between versions. It is not meant to resist
//! hash flooding; expressions are not untrusted network input.
//!
//! Mixing is FxHash-style (rotate, xor, multiply), cheap enough to run once
//! per constructed node, with a murmur3 finalizer so that every output bit
//! depends on every input bit, as hash tables need.

use core::hash::{Hash, Hasher};

const K: u64 = 0x517c_c1b7_2722_0a95;

/// Kinds of node, mixed in first so that, say, a symbol and a string with
/// the same name hash differently.
#[derive(Clone, Copy)]
#[repr(u64)]
pub(crate) enum Tag {
    Symbol = 1,
    Number = 2,
    String = 3,
    Normal = 4,
}

#[derive(Clone, Copy)]
pub(crate) struct StableHasher(u64);

impl StableHasher {
    pub(crate) fn new(tag: Tag) -> StableHasher {
        StableHasher(tag as u64)
    }

    #[inline]
    pub(crate) fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(K);
    }

    /// The hash of anything `Hash`, under `tag`.
    pub(crate) fn of<T: Hash + ?Sized>(tag: Tag, value: &T) -> u64 {
        let mut h = StableHasher::new(tag);
        value.hash(&mut h);
        h.finish()
    }
}

impl Hasher for StableHasher {
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.add(u64::from_le_bytes(chunk.try_into().expect("8 bytes")));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut last = [0; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(last));
        }
        // The length keeps "a" + "" and "" + "a" apart when several byte
        // strings are hashed in a row.
        self.add(bytes.len() as u64);
    }

    fn write_u8(&mut self, n: u8) {
        self.add(n.into());
    }

    fn write_u16(&mut self, n: u16) {
        self.add(n.into());
    }

    fn write_u32(&mut self, n: u32) {
        self.add(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        // The same word on 32- and 64-bit platforms.
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        // murmur3's fmix64.
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
}
