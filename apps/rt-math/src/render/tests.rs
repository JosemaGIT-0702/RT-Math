use std::time::Duration;

use rtm_lang::Span;
use unicode_width::UnicodeWidthStr;

use super::*;
use crate::diagnostic::Severity;
use crate::session::Form;

const PLAIN: Look = Look {
    colors: false,
    width: 40,
};

fn out(number: u64, text: &str, wrapper: Option<Form>, micros: u64) -> Output {
    Output {
        number,
        text: text.to_owned(),
        wrapper,
        warnings: Vec::new(),
        span: Span::default(),
        elapsed: Duration::from_micros(micros),
    }
}

/// `left` and `right` on one line of `PLAIN`'s 40 columns.
fn spread(left: &str, right: &str) -> String {
    let gap = 40 - left.width() - right.width();
    format!("{left}{}{right}\n", " ".repeat(gap))
}

#[test]
fn result_with_its_time_at_the_right() {
    let line = output(&out(3, "a + b", None, 12), false, &PLAIN);
    assert_eq!(line, spread("-> a + b", "12 µs"));
    assert_eq!(line.trim_end().width(), 40);
}

#[test]
fn numbers_and_wrappers_go_before_the_time() {
    let o = out(7, "Plus[a]", Some(Form::Full), 9);
    assert_eq!(
        output(&o, false, &PLAIN),
        spread("-> Plus[a]", "FullForm · 9.0 µs")
    );
    assert_eq!(
        output(&o, true, &PLAIN),
        spread("-> Plus[a]", "Out[7]//FullForm · 9.0 µs")
    );
    assert_eq!(
        output(&out(7, "x", None, 9), true, &PLAIN),
        spread("-> x", "Out[7] · 9.0 µs")
    );
}

#[test]
fn a_long_result_gets_its_time_on_the_next_line() {
    let below = "                                   12 µs\n";
    let text = "{aaaaaaaa, bbbbbbbbbb, cccccccccc}";
    assert_eq!(
        output(&out(1, text, None, 12), false, &PLAIN),
        format!("-> {text}\n{below}")
    );
    // One column short, 3 + 31 + 2 + 5: one space would be too close.
    let text = "{aaaaaaaa, bbbbbbbbbb, ccccccc}";
    assert_eq!(
        output(&out(1, text, None, 12), false, &PLAIN),
        format!("-> {text}\n{below}")
    );
    // Exactly enough room, 3 + 30 + 2 + 5 columns: two spaces between.
    let text = "{aaaaaaaa, bbbbbbbbbb, cccccc}";
    assert_eq!(
        output(&out(1, text, None, 12), false, &PLAIN),
        format!("-> {text}  12 µs\n")
    );
}

#[test]
fn wide_characters_take_two_columns() {
    let line = output(&out(1, "\"日本\"", None, 12), false, &PLAIN);
    assert_eq!(line, spread("-> \"日本\"", "12 µs"));
    // Counted by characters it would be two columns short.
    assert_eq!(line.trim_end().chars().count(), 38);
}

#[test]
fn messages_start_in_the_input_column() {
    let src = "f[a,]";
    let d = Diagnostic {
        severity: Severity::Warning,
        name: ("Syntax", "com"),
        message: "an argument is left out".to_owned(),
        span: Span::new(4, 4),
    };
    assert_eq!(
        warning(&d, src, &PLAIN),
        "   Syntax::com: an argument is left out\n   f[a,]\n       ^\n"
    );
    let d = Diagnostic {
        severity: Severity::Error,
        name: ("Syntax", "sntx"),
        ..d
    };
    assert_eq!(
        error(&d, src, &PLAIN),
        "-> Syntax::sntx: an argument is left out\n   f[a,]\n       ^\n"
    );
}

/// `text` without its ANSI color codes.
fn strip(text: &str) -> String {
    let mut plain = String::new();
    let mut escape = false;
    for c in text.chars() {
        match c {
            '\u{1b}' => escape = true,
            'm' if escape => escape = false,
            c if !escape => plain.push(c),
            _ => {}
        }
    }
    plain
}

#[test]
fn colors_only_when_asked() {
    let look = Look {
        colors: true,
        width: 40,
    };
    let line = output(&out(1, "a", None, 12), false, &look);
    // Colors take no columns: the time still ends in the last one.
    assert_eq!(strip(&line), output(&out(1, "a", None, 12), false, &PLAIN));
    // The arrow is one green run, so a ligature font can join it.
    assert!(line.starts_with(&RESULT.bold().paint("->").to_string()));

    let d = Diagnostic {
        severity: Severity::Error,
        name: ("Syntax", "sntx"),
        message: String::new(),
        span: Span::new(0, 1),
    };
    let text = error(&d, "]", &look);
    assert!(text.starts_with(&ERROR.bold().paint("->").to_string()));
    assert_eq!(strip(&text), error(&d, "]", &PLAIN));
}

#[test]
fn durations() {
    let cases = [
        (0, "0 ns"),
        (999, "999 ns"),
        (1_000, "1.0 µs"),
        (9_949, "9.9 µs"),
        (9_950, "10 µs"),
        (999_499, "999 µs"),
        (999_500, "1.0 ms"),
        (3_400_000, "3.4 ms"),
        (9_950_000, "10 ms"),
        (999_499_999, "999 ms"),
        (999_500_000, "1.00 s"),
        (2_500_000_000, "2.50 s"),
        (9_994_999_999, "9.99 s"),
        (9_995_000_000, "10 s"),
        (95_000_000_000, "95 s"),
    ];
    for (nanos, text) in cases {
        assert_eq!(duration(Duration::from_nanos(nanos)), text, "{nanos} ns");
    }
}
