// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `rtm` command: REPL and script runner for RT-Math.
//!
//! In Phase 1 nothing is evaluated: `rtm` reads each statement and writes
//! it back, in `InputForm` or, when the statement is wrapped in
//! `FullForm[...]`, in `FullForm`. The pieces:
//!
//! | Module | What it does |
//! |---|---|
//! | [`session`] | numbers statements, writes them back, knows nothing of terminals |
//! | [`diagnostic`] | errors and warnings, with the source line and a caret |
//! | [`repl`] | the interactive REPL, in a terminal |
//! | [`render`] | the lines the REPL prints below an input |
//! | [`highlight`] | colors the input as it is typed, matches brackets |
//! | [`complete`] | Tab completion of symbol names |
//! | [`plain`] | plain mode, for a file or piped input |
//! | [`cli`] | the command line |

pub mod cli;
pub mod complete;
pub mod diagnostic;
pub mod highlight;
pub mod plain;
pub mod render;
pub mod repl;
pub mod session;
