use super::*;
use crate::diagnostic::Severity;

/// The text of each event: `n: text`, `error Name::tag` or `quit n`.
fn run(session: &mut Session, src: &str) -> Vec<String> {
    session
        .submit(src)
        .map(|event| match event {
            Event::Output(o) => format!("{}: {}", o.number, o.text),
            Event::Error(d) => format!("error {}", d.message_name()),
            Event::Quit(code) => format!("quit {code}"),
        })
        .collect()
}

fn outputs(session: &mut Session, src: &str) -> Vec<Output> {
    session
        .submit(src)
        .map(|event| match event {
            Event::Output(output) => output,
            other => panic!("not an output: {other:?}"),
        })
        .collect()
}

#[test]
fn writes_input_form_and_numbers_statements() {
    let mut s = Session::new();
    assert_eq!(s.line(), 1);
    assert_eq!(run(&mut s, "a - 2b"), ["1: a - 2*b"]);
    assert_eq!(
        run(&mut s, "f[x_] := x^2\n(a + b) + c"),
        ["2: f[x_] := x^2", "3: a + b + c"]
    );
    assert_eq!(s.line(), 4);
}

#[test]
fn empty_submission_has_no_events() {
    let mut s = Session::new();
    assert!(run(&mut s, "").is_empty());
    assert!(run(&mut s, "  \n (* comment *)\n").is_empty());
    assert_eq!(s.line(), 1);
}

#[test]
fn trailing_semicolon_is_shown_for_now() {
    // No evaluator yet, so what was read is shown (decided 2026-12-10).
    let mut s = Session::new();
    assert_eq!(run(&mut s, "x = 5;"), ["1: x = 5;"]);
    assert_eq!(run(&mut s, "a; b"), ["2: a; b"]);
}

#[test]
fn outermost_form_wrapper_chooses_the_form() {
    let mut s = Session::new();
    let o = outputs(
        &mut s,
        "(a + b) + c // FullForm\nInputForm[a/b]\nFullForm[InputForm[x^2]]\n\
         x^2/y // TeXForm\nTeXForm[a -> TeXForm[b]]",
    );
    let shown: Vec<_> = o.iter().map(|o| (o.wrapper, o.text.as_str())).collect();
    assert_eq!(
        shown,
        [
            (Some(Form::Full), "Plus[Plus[a, b], c]"),
            (Some(Form::Input), "a/b"),
            // Only the outermost wrapper is special, as in Mathematica.
            (Some(Form::Full), "InputForm[Power[x, 2]]"),
            (Some(Form::TeX), r"\frac{x^2}{y}"),
            (Some(Form::TeX), r"a\to\mathrm{TeXForm}[b]"),
        ]
    );
    let plain = outputs(&mut s, "a + b");
    assert_eq!(plain[0].wrapper, None);
}

#[test]
fn wrapper_needs_exactly_one_argument_and_the_system_symbol() {
    let mut s = Session::new();
    assert_eq!(
        run(
            &mut s,
            "FullForm[]\nFullForm[a, b]\nFullForm\nGlobal`FullForm[a + b]"
        ),
        [
            "1: FullForm[]",
            "2: FullForm[a, b]",
            "3: FullForm",
            "4: Global`FullForm[a + b]"
        ]
    );
}

#[test]
fn error_stops_the_submission_and_takes_no_number() {
    let mut s = Session::new();
    assert_eq!(run(&mut s, "a\nf[x]]\nb"), ["1: a", "error Syntax::sntx"]);
    // The failed statement got no number, so the next one is 2.
    assert_eq!(run(&mut s, "b"), ["2: b"]);
}

#[test]
fn incomplete_text_is_an_error_when_submitted() {
    let mut s = Session::new();
    assert_eq!(run(&mut s, "f[x,"), ["error Syntax::sntxi"]);
    assert_eq!(s.line(), 1);
}

#[test]
fn quit_forms() {
    for (src, code) in [
        ("Quit", 0),
        ("Exit", 0),
        ("Quit[]", 0),
        ("Exit[]", 0),
        ("Quit[3]", 3),
        ("Exit[255]", 255),
    ] {
        let mut s = Session::new();
        assert_eq!(run(&mut s, src), [format!("quit {code}")], "{src}");
    }
    // Anything else is an ordinary statement: no evaluator to make sense
    // of it yet.
    let mut s = Session::new();
    assert_eq!(
        run(&mut s, "Quit[256]\nQuit[-1]\nQuit[1, 2]\nQuit[x]\nQuit[1.]"),
        [
            "1: Quit[256]",
            "2: Quit[-1]",
            "3: Quit[1, 2]",
            "4: Quit[x]",
            "5: Quit[1.]"
        ]
    );
}

#[test]
fn quit_stops_the_submission() {
    let mut s = Session::new();
    assert_eq!(run(&mut s, "a\nQuit[2]\nb"), ["1: a", "quit 2"]);
    assert_eq!(s.line(), 2);
}

#[test]
fn warnings_come_with_their_statement() {
    let mut s = Session::new();
    let o = outputs(&mut s, "a\nf[a,]\n(b\n c)");
    assert!(o[0].warnings.is_empty());
    let names: Vec<_> = o[1..]
        .iter()
        .map(|o| {
            let w = &o.warnings[0];
            assert_eq!(w.severity, Severity::Warning);
            w.message_name()
        })
        .collect();
    assert_eq!(names, ["Syntax::com", "Syntax::newl"]);
    assert_eq!(o[1].text, "f[a, Null]");
}

#[test]
fn outputs_know_their_span() {
    let mut s = Session::new();
    let src = "a + b\n  f[x]";
    let o = outputs(&mut s, src);
    assert_eq!(&src[o[0].span.start..o[0].span.end], "a + b");
    assert_eq!(&src[o[1].span.start..o[1].span.end], "f[x]");
}

#[test]
fn is_complete_asks_for_more_only_when_input_is_unfinished() {
    let s = Session::new();
    for src in ["", "a", "a\nb", "f[x]]", "f[x]] + (", "\"\\q\"", "a; b"] {
        assert!(s.is_complete(src), "{src:?}");
    }
    for src in ["f[x,", "a +", "\"abc", "(* c", "{a,\n b", "a\nf[", "a\\"] {
        assert!(!s.is_complete(src), "{src:?}");
    }
}

#[test]
fn at_end_tells_the_last_event() {
    let mut s = Session::new();
    let mut lasts = Vec::new();
    let mut statements = s.submit("a\nb (* c *)\n");
    assert!(!statements.at_end());
    while statements.next().is_some() {
        lasts.push(statements.at_end());
    }
    assert_eq!(lasts, [false, true]);

    for (src, expected) in [
        ("a\nf[x]]\nb", vec![false, true]),
        ("a\nQuit[]\nb", vec![false, true]),
        // Reading `a` looks at what follows it, so the unclosed comment is
        // the first event.
        ("a\n(* open", vec![true]),
    ] {
        let mut statements = s.submit(src);
        let mut lasts = Vec::new();
        while statements.next().is_some() {
            lasts.push(statements.at_end());
        }
        assert_eq!(lasts, expected, "{src:?}");
    }
}
