// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The kernel: a session on its own thread, and the handle that talks to
//! it.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};

use rtm_core::Expr;
use rtm_lang::ParseError;

use crate::failure::Message;
use crate::session::Session;

/// The stack of the evaluation thread: 256 MiB, reserved but only used as
/// deep evaluations need it (untouched pages cost no memory). RFC 0007,
/// "Sessions".
pub(crate) const STACK_SIZE: usize = 256 << 20;

/// A running RT-Math session, on a thread of its own.
///
/// The evaluator is plainly recursive, so it always runs on a thread with
/// a large stack (256 MiB, used as needed) that the kernel starts; nothing
/// else touches the session. [`evaluate`](Kernel::evaluate) hands an input
/// to that thread and returns its events as they come. Inputs are
/// evaluated one after the other, in the order they were given.
///
/// Dropping the kernel lets the thread finish the inputs it was given,
/// then waits for it to end.
///
/// ```
/// use rtm_eval::{Event, Kernel};
///
/// let kernel = Kernel::start()?;
/// let results: Vec<String> = kernel
///     .evaluate("f[x]\n{1, 2}")
///     .filter_map(|event| match event {
///         Event::Result(e) => Some(kernel.input_form(&e)),
///         _ => None,
///     })
///     .collect();
/// assert_eq!(results, ["f[x]", "{1, 2}"]);
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug)]
pub struct Kernel {
    requests: Option<Sender<Request>>,
    abort: AbortHandle,
    thread: Option<JoinHandle<()>>,
}

/// What a kernel is asked to evaluate.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Input {
    /// Source text: its statements are read and evaluated one at a time,
    /// each read with the session's contexts as the statements before it
    /// left them.
    Source(String),
    /// An expression, evaluated as one statement.
    Expr(Expr),
}

impl From<&str> for Input {
    fn from(src: &str) -> Input {
        Input::Source(src.to_owned())
    }
}

impl From<String> for Input {
    fn from(src: String) -> Input {
        Input::Source(src)
    }
}

impl From<Expr> for Input {
    fn from(e: Expr) -> Input {
        Input::Expr(e)
    }
}

/// What happens while an input is evaluated, sent as it happens.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Event {
    /// The value of a statement.
    Result(Expr),
    /// A message, issued while a statement was read or evaluated; it comes
    /// before the statement's value.
    Message(Message),
    /// The source could not be read from here on; the statements before
    /// were evaluated.
    SyntaxError(ParseError),
}

/// The events of one input, in order, as an iterator that waits for each.
/// It ends when the kernel is done with the input.
#[derive(Debug)]
pub struct Evaluation {
    events: Receiver<Event>,
}

impl Iterator for Evaluation {
    type Item = Event;

    fn next(&mut self) -> Option<Event> {
        self.events.recv().ok()
    }
}

/// Stops the running evaluation, which then gives `$Aborted`, as Ctrl-C
/// does in Mathematica. Cheap to clone and to send to another thread, such
/// as a signal handler's.
///
/// An abort only reaches the evaluation running when it is asked for: each
/// input starts with the flag down.
#[derive(Debug, Clone, Default)]
pub struct AbortHandle(Arc<AtomicBool>);

impl AbortHandle {
    /// Asks the running evaluation to stop.
    pub fn abort(&self) {
        self.0.store(true, Relaxed);
    }

    /// Whether an abort was asked for and not yet handled.
    pub(crate) fn is_set(&self) -> bool {
        self.0.load(Relaxed)
    }

    /// Takes the flag down.
    pub(crate) fn clear(&self) {
        self.0.store(false, Relaxed);
    }
}

/// An input with the channel for its events.
pub(crate) struct Request {
    pub(crate) input: Input,
    pub(crate) events: Sender<Event>,
}

impl Kernel {
    /// Starts a kernel with a new session.
    ///
    /// # Errors
    ///
    /// If the operating system cannot start the thread.
    pub fn start() -> io::Result<Kernel> {
        let (requests, inbox) = mpsc::channel::<Request>();
        let abort = AbortHandle::default();
        let flag = abort.clone();
        let thread = thread::Builder::new()
            .name("rtm-eval".into())
            .stack_size(STACK_SIZE)
            .spawn(move || {
                let mut session = Session::new(flag);
                for request in inbox {
                    session.run(request);
                }
            })?;
        Ok(Kernel {
            requests: Some(requests),
            abort,
            thread: Some(thread),
        })
    }

    /// Evaluates `input` after the inputs given before, and returns its
    /// events.
    ///
    /// If the kernel's thread has ended (a panic in the evaluator), the
    /// events end at once.
    pub fn evaluate(&self, input: impl Into<Input>) -> Evaluation {
        let (events, receiver) = mpsc::channel();
        if let Some(requests) = &self.requests {
            // A closed channel drops the request, which ends the events.
            let _ = requests.send(Request {
                input: input.into(),
                events,
            });
        }
        Evaluation { events: receiver }
    }

    /// A handle to abort the running evaluation.
    pub fn abort_handle(&self) -> AbortHandle {
        self.abort.clone()
    }

    /// `e` in `InputForm`, with the kernel's default contexts.
    ///
    /// A convenience for tests and examples until the session's contexts
    /// can be asked for (Phase 2 step 9).
    pub fn input_form(&self, e: &Expr) -> String {
        rtm_lang::input_form(e, &rtm_lang::Contexts::default()).to_string()
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        // Closing the channel ends the thread's loop once it is empty.
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            // A panic was already reported by the thread itself.
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
