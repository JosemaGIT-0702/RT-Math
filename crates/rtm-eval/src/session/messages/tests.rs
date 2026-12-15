// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use rtm_lang::Contexts;

use crate::failure::Severity;
use crate::kernel::{Event, Input, Kernel};
use crate::testing::{failure, run};

/// The values of `input`, printed in full, failures with their locations.
fn full(kernel: &Kernel, input: impl Into<Input>) -> Vec<String> {
    kernel
        .evaluate(input)
        .filter_map(|event| match event {
            Event::Result(e) => Some(kernel.input_form(&e)),
            _ => None,
        })
        .collect()
}

/// `Attributes::ssle` for `Attributes[n]`, in full.
fn ssle(n: &str, location: &str, expression: &str) -> String {
    format!(
        "Failure[\"ssle\", <|\"MessageTemplate\" :> Attributes::ssle, \
         \"MessageParameters\" -> {{Attributes[{n}], 1}}, \"Location\" -> {location}, \
         \"Expression\" :> {expression}|>]"
    )
}

#[test]
fn errors_print_and_are_the_value() {
    let kernel = Kernel::start().unwrap();
    let got = run(&kernel, "Attributes[1]");
    assert_eq!(
        got.messages,
        ["Attributes::ssle: Symbol or string expected at position 1 in Attributes[1]."]
    );
    assert_eq!(
        got.values,
        [failure("Attributes", "ssle", "Attributes[1], 1")]
    );
    let events: Vec<Event> = kernel.evaluate("Attributes[1]").collect();
    let [Event::Message(message), Event::Result(_)] = events.as_slice() else {
        panic!("{events:?}")
    };
    assert_eq!(message.name(), "Attributes::ssle");
    assert_eq!(message.severity(), Severity::Error);
}

#[test]
fn failures_are_located() {
    let kernel = Kernel::start().unwrap();
    // The call, as written: CodeParser's Source.
    assert_eq!(
        full(&kernel, "Attributes[1]"),
        [ssle("1", "{{1, 1}, {1, 14}}", "Attributes[1]")]
    );
    // The innermost call written in the source, in the statement's lines.
    assert_eq!(
        full(&kernel, "a;\n  g[Attributes[1]]"),
        [
            "Null".to_owned(),
            format!("g[{}]", ssle("1", "{{2, 5}, {2, 18}}", "Attributes[1]"))
        ]
    );
    // A call made by the evaluation is located at the nearest one written.
    assert_eq!(
        full(&kernel, "Attributes[{1}]"),
        [format!(
            "{{{}}}",
            ssle("1", "{{1, 1}, {1, 16}}", "Attributes[1]")
        )]
    );
    // An expression given as such has no location.
    let e = rtm_lang::parse("Attributes[1]", &Contexts::default()).unwrap();
    assert_eq!(
        full(&kernel, e),
        [
            "Failure[\"ssle\", <|\"MessageTemplate\" :> Attributes::ssle, \
          \"MessageParameters\" -> {Attributes[1], 1}, \"Expression\" :> Attributes[1]|>]"
        ]
    );
}

#[test]
fn repeated_messages_stop_after_three() {
    let kernel = Kernel::start().unwrap();
    let ssle = |n| {
        format!("Attributes::ssle: Symbol or string expected at position 1 in Attributes[{n}].")
    };
    let stop = "General::stop: Further output of Attributes::ssle will be suppressed during this calculation.";
    let got = run(
        &kernel,
        "{Attributes[1], Attributes[2], Attributes[3], Attributes[4]}; $MessageList",
    );
    assert_eq!(got.messages, [ssle(1), ssle(2), ssle(3), stop.to_owned()]);
    // As Mathematica: the messages not printed are not recorded.
    let held = "HoldForm[Attributes::ssle]";
    assert_eq!(
        got.values,
        [format!(
            "{{{held}, {held}, {held}, HoldForm[General::stop]}}"
        )]
    );
    // Each statement starts again.
    let got = run(&kernel, "Attributes[5]; $MessageList");
    assert_eq!(got.messages, [ssle(5)]);
    assert_eq!(got.values, [format!("{{{held}}}")]);
    assert_eq!(run(&kernel, "$MessageList").values, ["{}"]);
}

#[test]
fn message_failures_log_the_statement() {
    let kernel = Kernel::start().unwrap();
    assert_eq!(
        full(&kernel, "Attributes[1]; $MessageFailures"),
        [format!(
            "{{{}}}",
            ssle("1", "{{1, 1}, {1, 14}}", "Attributes[1]")
        )]
    );
    // The values change as messages come.
    assert_eq!(
        run(&kernel, "{$MessageList, Message[f::a], $MessageList}").values,
        ["{{}, Null, {HoldForm[f::a]}}"]
    );
    assert_eq!(run(&kernel, "$MessageFailures").values, ["{}"]);
}

#[test]
fn message_issues_messages() {
    let kernel = Kernel::start().unwrap();
    // Mathematica's texts.
    let got = run(&kernel, "Message[f::nope, 1, 2]");
    assert_eq!(
        got.messages,
        ["f::nope: -- Message text not found -- (1)(2)"]
    );
    assert_eq!(got.values, ["Null"]);
    assert_eq!(
        run(&kernel, "Message[f::nope]").messages,
        ["f::nope: -- Message text not found --"]
    );
    // A registered text, or General's; slots left over stay.
    assert_eq!(
        run(&kernel, "Message[Attributes::ssle, g]").messages,
        ["Attributes::ssle: Symbol or string expected at position `2` in g."]
    );
    assert_eq!(
        run(&kernel, "Message[g::argx, g, 3]").messages,
        ["g::argx: g called with 3 arguments; 1 argument is expected."]
    );
    // Errors in calling it fail (RFC 0002, deviation 15).
    let got = run(&kernel, "Message[1]");
    assert_eq!(
        got.messages,
        [
            "Message::name: Message name 1 is not of the form symbol::name or symbol::name::language."
        ]
    );
    assert_eq!(got.values, [failure("Message", "name", "1")]);
    assert_eq!(
        run(&kernel, "Message[]").messages,
        ["Message::argm: Message called with 0 arguments; 1 or more arguments are expected."]
    );
}

#[test]
fn message_names_give_registered_texts() {
    let kernel = Kernel::start().unwrap();
    assert_eq!(
        run(&kernel, "Thread::tdlen").values,
        ["\"Objects of unequal length in `1` cannot be combined.\""]
    );
    // Not General's, as in Mathematica.
    assert_eq!(run(&kernel, "g::argx").values, ["g::argx"]);
}

#[test]
fn failures_print_once() {
    let kernel = Kernel::start().unwrap();
    let got = run(
        &kernel,
        "SetAttributes[nf, NumericFunction]; nf[nf[Integrate[x]], y]",
    );
    assert_eq!(
        got.messages,
        ["General::unavail: Integrate is not available in RT-Math yet."]
    );
}

#[test]
fn syntax_warnings_are_messages() {
    let kernel = Kernel::start().unwrap();
    let events: Vec<Event> = kernel.evaluate("f[a,]; $MessageFailures").collect();
    let [Event::Message(message), Event::Result(value)] = events.as_slice() else {
        panic!("{events:?}")
    };
    assert_eq!(message.name(), "Syntax::com");
    assert_eq!(message.severity(), Severity::Warning);
    assert_eq!(
        message.text(),
        "an argument is left out and reads as `Null`"
    );
    // A warning is logged as a Warning, laid out as a Failure.
    let logged = "Warning[\"com\", <|\"MessageTemplate\" :> Syntax::com, \
                  \"MessageParameters\" -> {}, \"Location\" -> {{1, 5}, {1, 5}}|>]";
    assert_eq!(kernel.input_form(value), format!("{{{logged}}}"));
    assert_eq!(kernel.input_form(message.expr()), logged);
}
