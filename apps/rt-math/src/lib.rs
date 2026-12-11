// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `rtm` command: REPL and script runner for RT-Math.
//!
//! In Phase 1 nothing is evaluated yet: `rtm` reads each statement and
//! writes it back, in `InputForm`, or in `FullForm` or `TeXForm` when the
//! statement asks for it. That is the Phase 1 milestone: input parses, builds and prints
//! back. Run in a terminal, `rtm` is an interactive REPL; given a file or
//! piped input, it writes one line per statement (plain mode).
//!
//! # The pieces
//!
//! | Module | What it does |
//! |---|---|
//! | [`session`] | numbers statements and writes them back; knows nothing of terminals |
//! | [`diagnostic`] | errors and warnings, with the source line and a caret |
//! | [`repl`] | the interactive REPL, on the `reedline` line editor |
//! | [`render`] | the lines the REPL prints below an input |
//! | [`highlight`] | colors the input as it is typed, matches brackets |
//! | [`complete`] | Tab completion of symbol names |
//! | [`plain`] | plain mode, for a file or piped input |
//! | [`cli`] | the command line |
//!
//! Front ends drive a [`Session`](session::Session), which hands back what
//! came of each statement as it is read:
//!
//! ```
//! use rt_math::session::{Event, Session};
//!
//! let mut session = Session::new();
//! let src = "a - 2b\n(a + b) + c // FullForm\nf[x]]";
//! let mut lines = Vec::new();
//! for event in session.submit(src) {
//!     match event {
//!         Event::Output(out) => lines.push(format!("{} {}", out.number, out.text)),
//!         Event::Error(error) => lines.push(error.message_name()),
//!         Event::Quit(code) => lines.push(format!("quit {code}")),
//!     }
//! }
//! assert_eq!(lines, ["1 a - 2*b", "2 Plus[Plus[a, b], c]", "Syntax::sntx"]);
//! // The statement that failed took no number.
//! assert_eq!(session.line(), 3);
//! // The REPL asks for another line while the input is unfinished.
//! assert!(!session.is_complete("f[x,"));
//! ```
//!
//! # The REPL
//!
//! `rtm` with no file, with both standard input and output on a terminal,
//! starts the REPL. The input follows `<-`, with its number `In[n]` at the
//! right; each result follows a green `->`, with how long the statement
//! took at the right, in grey; an error takes the result's place, after a
//! red `->`. A blank line ends each exchange:
//!
//! ```text
//! <- f[x_] := x^2 + 1                                          In[1]
//! -> f[x_] := x^2 + 1                                         148 µs
//!
//! <- f[a,]                                                     In[2]
//!    Syntax::com: an argument is left out and reads as `Null`
//!    f[a,]
//!        ^
//! -> f[a, Null]                                               163 µs
//!
//! <- a                                                         In[3]
//!    (b + c) // FullForm
//! -> a                                                Out[3] · 62 µs
//! -> Plus[b, c]                             Out[4]//FullForm · 71 µs
//!
//! <- x^2/y // TeXForm                                          In[5]
//! -> \frac{x^2}{y}                                   TeXForm · 58 µs
//!
//! <- f[x]]                                                     In[6]
//! -> Syntax::sntx: expected the end of the statement, found `]`
//!    f[x]]
//!        ^
//! ```
//!
//! `<-` and `->` are written for fonts with programming ligatures (Fira
//! Code and others), which draw them as arrows. Input, results and
//! messages start in the same column, so a quoted source line lines up
//! with the line typed. The grey label names the form when the statement
//! asked for one, and `Out[n]` when the input held more than one statement,
//! as Mathematica's `Out[4]//FullForm=`; a result too long to leave room
//! for it gets the label on the line below.
//!
//! | Key | Does |
//! |---|---|
//! | Enter | submits the input, or starts a new line while it is unfinished (an open bracket, string or comment, or an operator at the end) |
//! | Alt-Enter | starts a new line |
//! | → | takes the grey suggestion: the latest history entry starting with what is typed |
//! | ↑ ↓, Ctrl-R | history, kept in `rtm/history` in the user data directory (`~/.local/share` on Linux, `~/Library/Application Support` on macOS, `%APPDATA%` on Windows), as RFCs 0003 and 0006 place the user's methods |
//! | Tab, Shift-Tab | complete the name before the cursor, and move through the menu when there are several |
//! | Ctrl-C | clears the input |
//! | Ctrl-D, `Quit`, `Exit` | end the session; `Quit[n]` ends it with exit code `n` |
//!
//! The input is colored as the parser will read it, following
//! Mathematica's notebooks where they have a convention:
//!
//! | Color | What |
//! |---|---|
//! | blue | symbols that are not ``System` `` (Mathematica: undefined symbols) |
//! | green italic | patterns and slots: `x_`, `__h`, `#2` |
//! | grey italic | comments |
//! | yellow, purple | strings, numbers |
//! | red bold | what cannot be read, and brackets that close nothing or the wrong thing |
//! | cyan bold | the bracket at the cursor and its partner |
//!
//! Colors are left out when `NO_COLOR` is set (<https://no-color.org>);
//! they are the terminal's 16 colors, so its theme decides their shades.
//!
//! # Plain mode
//!
//! With a file (`rtm file.rtm`) or piped input (`echo 'a - 2b' | rtm`),
//! `rtm` writes one line per statement to standard output, with no prompts
//! or colors. Errors and warnings go to standard error, as compilers write
//! them, so editors can jump to them:
//!
//! ```text
//! file.rtm:2:5: warning: Syntax::com: an argument is left out and reads as `Null`
//!   f[a,]
//!       ^
//! ```
//!
//! Reading stops at the first error, as Mathematica's `Get` does: after it
//! there is no telling where the next statement starts. The exit status is
//! 0 when every statement was read, 1 after an error, 2 for a bad command
//! line or input that cannot be read, and `n` after `Quit[n]`.
//!
//! # Statements
//!
//! - **Numbers.** Each statement gets the next number, `In[n]`, even when
//!   one input holds several. A statement that fails to read gets none, so
//!   retyping it fixed gets the same number.
//! - **Forms.** A statement written `FullForm[e]` or `e // FullForm` (and
//!   likewise `InputForm` and `TeXForm`) shows `e` in that form, as
//!   Mathematica's output wrappers do; only the outermost one counts, and
//!   nothing is evaluated: `(a + b) + c // FullForm` is
//!   `Plus[Plus[a, b], c]`, not flattened, and `x^2/y // TeXForm` is
//!   `\frac{x^2}{y}`, LaTeX to paste into a paper.
//! - **Quitting.** `Quit`, `Exit`, `Quit[]`, `Exit[]`, and `Quit[n]` or
//!   `Exit[n]` for `n` from 0 to 255 end the session; other arguments make
//!   an ordinary statement, since there is no evaluator to complain.
//! - **Messages** keep Mathematica's names (`Syntax::sntx`, `Syntax::com`),
//!   so that `Off[...]` can name them once it exists.
//!
//! # Differences from Mathematica
//!
//! - A statement ending in `;` is shown, `x = 5;`, where Mathematica shows
//!   nothing: without an evaluator, showing what was read is the point. The
//!   evaluator brings back Mathematica's behavior.
//! - The REPL's look (arrows, grey labels, colors) is RT-Math's own; the
//!   numbering and the `Out[n]//FullForm` label follow Mathematica's
//!   terminal.
//!
//! # Not yet
//!
//! - Evaluation (Phase 2), and with it `%` and `Out[n]` giving earlier
//!   results; for now they print as written.
//! - Names: only the ``System` `` symbols RT-Math defines so far exist (about
//!   a hundred), so `Sin` reads as ``Global`Sin``, shows in blue and is not
//!   offered by completion until the evaluator defines it.
//! - Contexts: the line editor reads with its own copy of the session's
//!   `$Context` and `$ContextPath`; once `Begin[...]` can change them
//!   (Phase 2), the two must share them.
//! - A configuration file for the REPL's colors and features (the user
//!   configuration file of RFC 0006), and later maybe a graphical one.

pub mod cli;
pub mod complete;
pub mod diagnostic;
pub mod highlight;
pub mod plain;
pub mod render;
pub mod repl;
pub mod session;
