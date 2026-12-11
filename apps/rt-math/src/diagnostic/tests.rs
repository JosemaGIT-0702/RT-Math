use rtm_lang::{Contexts, Parser, parse};

use super::*;

fn error(src: &str) -> Diagnostic {
    Diagnostic::from_error(&parse(src, &Contexts::default()).unwrap_err())
}

fn warning(src: &str) -> Diagnostic {
    let parsed = Parser::new(src)
        .next_statement(&Contexts::default())
        .unwrap()
        .unwrap();
    Diagnostic::from_warning(&parsed.warnings[0])
}

/// The snippet as the two lines it prints, and its position.
fn show(d: &Diagnostic, src: &str) -> (usize, usize, String) {
    let s = d.snippet(src);
    (s.line, s.column, format!("{}\n{}", s.text, s.caret))
}

#[test]
fn error_fields() {
    let d = error("f[x]]");
    assert_eq!(d.severity, Severity::Error);
    assert_eq!(d.message_name(), "Syntax::sntx");
    assert_eq!(d.message, "expected the end of the statement, found `]`");
    assert_eq!(d.severity.to_string(), "error");
}

#[test]
fn warning_fields() {
    let d = warning("f[a,]");
    assert_eq!(d.severity, Severity::Warning);
    assert_eq!(d.message_name(), "Syntax::com");
    assert_eq!(d.severity.to_string(), "warning");
}

#[test]
fn caret_under_the_span() {
    let src = "f[x]]";
    assert_eq!(show(&error(src), src), (1, 5, "f[x]]\n    ^".into()));
    let src = "\"\\q\"";
    assert_eq!(show(&error(src), src), (1, 2, "\"\\q\"\n ^^".into()));
}

#[test]
fn empty_span_gets_one_caret() {
    // The warning's span is the gap between `,` and `]`, which is empty.
    let src = "f[a,]";
    assert_eq!(show(&warning(src), src), (1, 5, "f[a,]\n    ^".into()));
}

#[test]
fn span_on_a_later_line() {
    let src = "a\n\nf[x]]\nb";
    let ctx = Contexts::default();
    let mut parser = Parser::new(src);
    parser.next_statement(&ctx).unwrap().unwrap();
    let d = Diagnostic::from_error(&parser.next_statement(&ctx).unwrap().unwrap_err());
    assert_eq!(show(&d, src), (3, 5, "f[x]]\n    ^".into()));
}

#[test]
fn multi_line_span_stops_at_the_end_of_its_first_line() {
    let src = "a\r\nbcd\r\nef";
    let d = Diagnostic {
        severity: Severity::Error,
        name: ("Syntax", "sntx"),
        message: String::new(),
        span: Span::new(4, 10),
    };
    // `\r\n` is not part of the line, nor of the carets.
    assert_eq!(show(&d, src), (2, 2, "bcd\n ^^".into()));
}

#[test]
fn span_at_the_end_of_the_input() {
    let src = "ab";
    let d = Diagnostic {
        severity: Severity::Error,
        name: ("Syntax", "sntx"),
        message: String::new(),
        span: Span::new(2, 2),
    };
    assert_eq!(show(&d, src), (1, 3, "ab\n  ^".into()));
    let src = "ab\n";
    let d = Diagnostic {
        span: Span::new(3, 3),
        ..d
    };
    assert_eq!(show(&d, src), (2, 1, "\n^".into()));
}

#[test]
fn carets_follow_column_widths() {
    // `日本` takes four columns.
    let src = "\"日本\" + ]";
    assert_eq!(show(&error(src), src).2, format!("{src}\n         ^"));
    let mut d = Diagnostic {
        severity: Severity::Error,
        name: ("Syntax", "sntx"),
        message: String::new(),
        span: Span::new(1, 7),
    };
    assert_eq!(show(&d, src).2, format!("{src}\n ^^^^"));
    // `é` written as `e` and a combining accent takes one.
    let src = "\"e\u{301}x\"";
    d.span = Span::new(4, 5);
    assert_eq!(show(&d, src).2, format!("{src}\n  ^"));
}

#[test]
fn tabs_are_kept_and_characters_count_once() {
    let src = "\tαβ + ]";
    let d = error(src);
    assert_eq!(show(&d, src), (1, 7, "\tαβ + ]\n\t     ^".into()));
}
