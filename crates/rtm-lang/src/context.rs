// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `$Context` and `$ContextPath`: turning names into symbols and back.

use core::fmt;

use rtm_core::{SymbolError, SymbolId};

use crate::chars;
use crate::lexer::{is_name_char, is_name_start};

#[cfg(test)]
mod tests;

/// The contexts that short names are resolved in: `$Context`, where new
/// symbols go, and `$ContextPath`, where existing ones are looked up.
///
/// The parser resolves names while it reads, as Mathematica does (RFC 0002,
/// "Parser implementation"), and the printers use the same contexts to
/// decide whether a short name is enough.
///
/// ```
/// use rtm_core::SymbolId;
/// use rtm_lang::Contexts;
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let ctx = Contexts::default(); // Global`, with System` and Global` on the path
/// assert_eq!(ctx.resolve("List")?, rtm_core::system::List);
/// assert_eq!(ctx.resolve("x")?, SymbolId::intern("Global`x")?);
/// assert_eq!(ctx.resolve("Other`x")?, SymbolId::intern("Other`x")?);
/// assert!(ctx.prints_short(SymbolId::intern("Global`x")?));
/// assert!(!ctx.prints_short(SymbolId::intern("Other`x")?));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Contexts {
    context: Box<str>,
    path: Box<[Box<str>]>,
}

/// A context name that is not of the form ``a`b`...`` (name parts, each
/// followed by a backtick).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InvalidContext(pub Box<str>);

impl fmt::Display for InvalidContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not a context name such as \"Global`\"", self.0)
    }
}

impl std::error::Error for InvalidContext {}

/// The context names of `path`, checked.
fn checked_path<I>(path: I) -> Result<Box<[Box<str>]>, InvalidContext>
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    path.into_iter()
        .map(|c| check_context(c.as_ref()).map(|()| c.as_ref().into()))
        .collect()
}

fn check_context(name: &str) -> Result<(), InvalidContext> {
    let valid = name.strip_suffix('`').is_some_and(|parts| {
        parts.split('`').all(|part| {
            let mut chars = part.chars();
            chars.next().is_some_and(is_name_start) && chars.all(is_name_char)
        })
    });
    if valid {
        Ok(())
    } else {
        Err(InvalidContext(name.into()))
    }
}

impl Default for Contexts {
    /// ``$Context = "Global`"`` and ``$ContextPath = {"System`", "Global`"}``,
    /// as in a fresh Mathematica session.
    fn default() -> Contexts {
        Contexts {
            context: "Global`".into(),
            path: Box::new(["System`".into(), "Global`".into()]),
        }
    }
}

impl Contexts {
    /// Contexts with `$Context` set to `context` and `$ContextPath` to
    /// `path`, searched in order.
    ///
    /// # Errors
    ///
    /// If a name is not a context, such as `"Global"` (no backtick) or
    /// ``"1a`"``.
    pub fn new<I>(context: &str, path: I) -> Result<Contexts, InvalidContext>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        check_context(context)?;
        Ok(Contexts {
            context: context.into(),
            path: checked_path(path)?,
        })
    }

    /// Sets `$Context` to `context`.
    ///
    /// # Errors
    ///
    /// If `context` is not a context name, as for [`new`](Self::new); then
    /// nothing changes.
    pub fn set_context(&mut self, context: &str) -> Result<(), InvalidContext> {
        check_context(context)?;
        self.context = context.into();
        Ok(())
    }

    /// Sets `$ContextPath` to `path`.
    ///
    /// # Errors
    ///
    /// If a name is not a context, as for [`new`](Self::new); then nothing
    /// changes.
    pub fn set_path<I>(&mut self, path: I) -> Result<(), InvalidContext>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        self.path = checked_path(path)?;
        Ok(())
    }

    /// `$Context`: where new symbols are created.
    pub fn context(&self) -> &str {
        &self.context
    }

    /// `$ContextPath`: where short names are looked up, in order.
    pub fn path(&self) -> impl ExactSizeIterator<Item = &str> {
        self.path.iter().map(|c| &**c)
    }

    /// The symbol a name means, created if needed, by Mathematica's rules
    /// (checked with Mathematica 2026-12-09):
    ///
    /// - ``a`b`` is a full name.
    /// - `` `b`` is relative to `$Context`: ``Global`b``.
    /// - A short name `b` is the first existing symbol ``c`b`` for `c` on
    ///   `$ContextPath`, in order. Otherwise it is in `$Context`, existing
    ///   or new. So with `$Context` ``Ctx` `` and ``System` `` on the path,
    ///   `Sin` is ``System`Sin`` even when ``Ctx`Sin`` exists.
    ///
    /// # Errors
    ///
    /// As for [`SymbolId::intern`]; for names from the lexer only
    /// [`SymbolError::TooManySymbols`].
    pub fn resolve(&self, name: &str) -> Result<SymbolId, SymbolError> {
        if let Some(relative) = name.strip_prefix('`') {
            return SymbolId::intern(&format!("{}{relative}", self.context));
        }
        if name.contains('`') {
            return SymbolId::intern(name);
        }
        let mut full = String::with_capacity(32);
        for context in &self.path {
            if let Some(id) = lookup(&mut full, context, name) {
                return Ok(id);
            }
        }
        full.clear();
        full.push_str(&self.context);
        full.push_str(name);
        SymbolId::intern(&full)
    }

    /// The symbol a name means by the rules of [`resolve`](Self::resolve),
    /// if it exists: none is created.
    pub fn find(&self, name: &str) -> Option<SymbolId> {
        if let Some(relative) = name.strip_prefix('`') {
            return SymbolId::lookup(&format!("{}{relative}", self.context));
        }
        if name.contains('`') {
            return SymbolId::lookup(name);
        }
        self.lookup_short(name)
    }

    /// The symbol a short name means, if it exists, without creating one.
    fn lookup_short(&self, short: &str) -> Option<SymbolId> {
        let mut full = String::with_capacity(32);
        self.path
            .iter()
            .chain([&self.context])
            .find_map(|context| lookup(&mut full, context, short))
    }

    /// Whether the symbol can be written by its short name: reading the
    /// short name back gives the same symbol. Otherwise printers write the
    /// full name, as Mathematica does (``Ctx`Sin`` when ``System`Sin``
    /// shadows it).
    pub fn prints_short(&self, id: SymbolId) -> bool {
        let name = id.name();
        // `π` alone reads as Pi, so a symbol named π needs its context.
        chars::letter_like_symbol(name.short()).is_none()
            && self.lookup_short(name.short()) == Some(id)
    }
}

fn lookup(buffer: &mut String, context: &str, short: &str) -> Option<SymbolId> {
    buffer.clear();
    buffer.push_str(context);
    buffer.push_str(short);
    SymbolId::lookup(buffer)
}
