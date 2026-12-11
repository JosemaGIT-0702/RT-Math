// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The interactive REPL: a line editor (reedline) around a [`Session`].
//!
//! Enter submits the input once it is complete and starts a new line
//! while it is not (an open bracket, string or comment, or an operator at
//! the end). History is kept in the user data directory, and the most
//! recent entry starting with what is typed is suggested in grey (→
//! takes it). The input is colored as it is typed, and the bracket at the
//! cursor shows its partner ([`highlight`](crate::highlight)). Tab
//! completes symbol names in a menu ([`complete`](crate::complete));
//! Tab and Shift-Tab move through it. Ctrl-C clears the input; Ctrl-D on
//! an empty line, `Quit` or `Exit` ends the session.

use std::borrow::Cow;
use std::io::{self, Write};
use std::path::PathBuf;

use nu_ansi_term::{Color, Style};
use reedline::{
    ColumnarMenu, DefaultHinter, Emacs, FileBackedHistory, KeyCode, KeyModifiers, MenuBuilder,
    Prompt, PromptEditMode, PromptHistorySearch, PromptHistorySearchStatus, Reedline,
    ReedlineEvent, ReedlineMenu, Signal, ValidationResult, Validator, default_emacs_keybindings,
};
use rtm_lang::Contexts;

use crate::complete::NameCompleter;
use crate::highlight::InputHighlighter;
use crate::render::{self, INPUT, Look, QUIET};
use crate::session::{self, Event, Session};

/// The name of the completion menu, as key bindings refer to it.
const COMPLETION_MENU: &str = "completion_menu";

/// How many inputs the history file keeps.
const HISTORY_SIZE: usize = 10_000;

/// Runs the REPL until the user quits, and returns the exit code.
///
/// # Errors
///
/// When the terminal cannot be read or written.
pub fn run(session: &mut Session, colors: bool) -> io::Result<u8> {
    let mut keys = default_emacs_keybindings();
    keys.add_binding(
        KeyModifiers::NONE,
        KeyCode::Tab,
        ReedlineEvent::UntilFound(vec![
            ReedlineEvent::Menu(COMPLETION_MENU.to_owned()),
            ReedlineEvent::MenuNext,
        ]),
    );
    keys.add_binding(
        KeyModifiers::SHIFT,
        KeyCode::BackTab,
        ReedlineEvent::MenuPrevious,
    );
    let contexts = session.contexts();
    let mut editor = Reedline::create()
        .with_edit_mode(Box::new(Emacs::new(keys)))
        .with_validator(Box::new(InputValidator {
            contexts: contexts.clone(),
        }))
        .with_highlighter(Box::new(InputHighlighter {
            contexts: contexts.clone(),
        }))
        .with_completer(Box::new(NameCompleter {
            contexts: contexts.clone(),
        }))
        .with_menu(ReedlineMenu::EngineCompleter(Box::new(
            // No marker: the prompt stays `<- ` while the menu is open.
            ColumnarMenu::default()
                .with_name(COMPLETION_MENU)
                .with_marker(""),
        )))
        .with_quick_completions(true)
        .with_partial_completions(true)
        .with_history(history())
        .with_hinter(Box::new(
            DefaultHinter::default().with_style(Style::new().fg(QUIET)),
        ))
        .with_ansi_colors(colors);

    let mut out = io::stdout();
    let banner = format!(
        "RT-Math {} · nothing is evaluated yet · Ctrl-D quits",
        env!("CARGO_PKG_VERSION")
    );
    let look = Look { colors, width: 0 };
    writeln!(out, "{}\n", paint(&look, QUIET, &banner))?;

    loop {
        let prompt = InputPrompt {
            line: session.line(),
        };
        match editor.read_line(&prompt).map_err(io::Error::other)? {
            Signal::Success(src) => {
                let look = Look {
                    colors,
                    width: terminal_width(),
                };
                if let Some(code) = show(session, &src, &look, &mut out)? {
                    return Ok(code);
                }
            }
            Signal::CtrlD => return Ok(0),
            // Ctrl-C and anything else: a fresh line.
            _ => {}
        }
    }
}

/// Reads one submission and prints what came of each statement, then a
/// blank line to set it apart from the next input (none when nothing was
/// printed). Returns the exit code if a statement quits.
fn show(
    session: &mut Session,
    src: &str,
    look: &Look,
    out: &mut impl Write,
) -> io::Result<Option<u8>> {
    let mut statements = session.submit(src);
    let mut first = true;
    while let Some(event) = statements.next() {
        match event {
            Event::Output(output) => {
                for warning in &output.warnings {
                    out.write_all(render::warning(warning, src, look).as_bytes())?;
                }
                let numbered = !(first && statements.at_end());
                out.write_all(render::output(&output, numbered, look).as_bytes())?;
            }
            Event::Error(error) => out.write_all(render::error(&error, src, look).as_bytes())?,
            Event::Quit(code) => return Ok(Some(code)),
        }
        out.flush()?;
        first = false;
    }
    if !first {
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(None)
}

fn paint(look: &Look, color: Color, text: &str) -> String {
    if look.colors {
        color.paint(text).to_string()
    } else {
        text.to_owned()
    }
}

fn terminal_width() -> usize {
    crossterm::terminal::size().map_or(80, |(columns, _)| usize::from(columns))
}

/// The history, in `<user data dir>/rtm/history`; in memory only, with a
/// note, when that file cannot be used.
fn history() -> Box<FileBackedHistory> {
    let file = history_path().ok_or_else(|| "no user data directory".to_owned());
    let history = file.and_then(|path| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        FileBackedHistory::with_file(HISTORY_SIZE, path.clone())
            .map_err(|e| format!("{}: {e}", path.display()))
    });
    match history {
        Ok(history) => Box::new(history),
        Err(reason) => {
            eprintln!("rtm: history is not saved ({reason})");
            Box::new(FileBackedHistory::new(HISTORY_SIZE).expect("a capacity above zero"))
        }
    }
}

/// Where the history file goes: `rtm/history` in the platform's user data
/// directory (`~/.local/share` on Linux, `~/Library/Application Support`
/// on macOS, `%APPDATA%` on Windows), as RFCs 0003 and 0006 place the
/// user's methods and default project.
pub fn history_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("rtm").join("history"))
}

/// Asks for another line while the input is incomplete.
///
/// It reads with its own copy of the session's contexts, since the editor
/// owns it. That is enough while nothing changes `$Context`; once the
/// evaluator can (`Begin`, Phase 2), the two must share them.
struct InputValidator {
    contexts: Contexts,
}

impl Validator for InputValidator {
    fn validate(&self, line: &str) -> ValidationResult {
        if session::is_complete(line, &self.contexts) {
            ValidationResult::Complete
        } else {
            ValidationResult::Incomplete
        }
    }
}

/// The prompt: `<- ` before the input, spaces before each further line of
/// it, and `In[n]` in grey at the right of the first line.
struct InputPrompt {
    line: u64,
}

impl Prompt for InputPrompt {
    // The prompt is the left prompt rather than the indicator: with an empty
    // left prompt reedline (0.53) does not count the input's width and
    // draws `In[n]` over input that reaches it.
    fn render_prompt_left(&self) -> Cow<'_, str> {
        Cow::Borrowed(render::PROMPT)
    }

    fn render_prompt_right(&self) -> Cow<'_, str> {
        Cow::Owned(format!("In[{}]", self.line))
    }

    fn render_prompt_indicator(&self, _mode: PromptEditMode) -> Cow<'_, str> {
        Cow::Borrowed("")
    }

    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        Cow::Borrowed(render::CONTINUATION)
    }

    fn render_prompt_history_search_indicator(&self, search: PromptHistorySearch) -> Cow<'_, str> {
        let failing = match search.status {
            PromptHistorySearchStatus::Passing => "",
            PromptHistorySearchStatus::Failing => "no match: ",
        };
        Cow::Owned(format!("({failing}{}) ", search.term))
    }

    fn get_prompt_color(&self) -> reedline::Color {
        INPUT
    }

    fn get_prompt_multiline_color(&self) -> reedline::Color {
        INPUT
    }

    fn get_indicator_color(&self) -> reedline::Color {
        INPUT
    }

    fn get_prompt_right_color(&self) -> reedline::Color {
        QUIET
    }
}

#[cfg(test)]
mod tests;
