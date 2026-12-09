// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Parser tests. Texts marked "Mathematica" are Mathematica's own output
//! or were checked with it 2026-12-09.

use rtm_core::SymbolId;

use super::*;
use crate::print::full_form;

/// `src` parsed and printed back in `FullForm`.
fn ff(src: &str) -> String {
    let ctx = Contexts::default();
    let expr = parse(src, &ctx).unwrap_or_else(|e| panic!("{src:?}: {e}"));
    full_form(&expr, &ctx).to_string()
}

fn error(src: &str) -> ParseError {
    parse(src, &Contexts::default()).expect_err(src)
}

fn unexpected(found: &str, expected: &'static str) -> ErrorKind {
    ErrorKind::Unexpected {
        found: found.into(),
        expected,
    }
}

#[test]
fn mathematica_full_form_reads_back() {
    // Mathematica's FullForm output, unchanged by reading and printing.
    for text in [
        "List[1.5`, 1.`*^20, 1.5`30., 2.5`30.*^40, -1.5`, 0.`, Rational[1, 3], \
         Rational[-1, 3], 100000.`, 0.00001`, 123456789012345678901234567890, -7, 1.`*^-20]",
        r#"List["a\"b\\c", "x\ny\tz", "\[Rule]", "a\001b", "\!\(x\)"]"#,
        r#""\177\200\237\[NonBreakingSpace]\[YDoubleDot]\[CapitalABar]\t\n\r\b\f\[RawEscape]\:f8ff""#,
        "List[x, Plus, Foo`bar, f[][a][b]]",
        "HoldComplete[Plus[a, Times[-1, b]]]",
        "HoldComplete[Plus[a, Times[-1, 2, b]]]",
        "HoldComplete[Times[2, Power[3, -1]]]",
        "List[]",
        "f[a, Null]",
    ] {
        assert_eq!(ff(text), text);
    }
}

#[test]
fn forms_that_print_differently() {
    // Mathematica: f[a,] is f[a, Null], and so on.
    assert_eq!(ff("f[a,]"), "f[a, Null]");
    assert_eq!(ff("f[,]"), "f[Null, Null]");
    assert_eq!(ff("f[,a]"), "f[Null, a]");
    assert_eq!(ff("{,}"), "List[Null, Null]");
    assert_eq!(ff("{a,}"), "List[a, Null]");
    assert_eq!(ff("{}"), "List[]");
    assert_eq!(ff("f[]"), "f[]");
    assert_eq!(ff("f [a]"), "f[a]");
    assert_eq!(ff("g[f\n[a]]"), "g[f[a]]");
    assert_eq!(ff("{\n  a,\n  b\n}"), "List[a, b]");
    // Mathematica: a minus before a number, with or without a space.
    assert_eq!(ff("- 2"), "-2");
    assert_eq!(ff("{-\n2}"), "List[-2]");
    assert_eq!(ff("f[- 2.5`30]"), "f[-2.5`30.]");
    // Whitespace and comments are not kept.
    assert_eq!(ff("f[ a , (* note *) b ]"), "f[a, b]");
    // Characters beyond ASCII print as themselves.
    assert_eq!(ff(r#"f[\[Alpha], "\[Alpha]", "α"]"#), r#"f[α, "α", "α"]"#);
    assert_eq!(ff("π"), "Pi");
    assert_eq!(ff("16^^FF"), "255");
}

#[test]
fn rational_text_stays_an_expression() {
    // As in Mathematica: Rational[1, 3] read back is a normal expression;
    // evaluation turns it into the number.
    let expr = parse("Rational[1, 3]", &Contexts::default()).unwrap();
    let rational = SymbolId::intern("System`Rational").unwrap();
    assert!(expr.has_head(rational));
    assert_eq!(expr.args().len(), 2);
}

#[test]
fn statements() {
    let ctx = Contexts::default();
    let src = "a\nb[\n  1]\n\n(* c *) c[x][y]";
    let mut parser = Parser::new(src);
    let mut texts = Vec::new();
    while let Some(statement) = parser.next_statement(&ctx) {
        let statement = statement.unwrap();
        texts.push((full_form(&statement.expr, &ctx).to_string(), statement.span));
    }
    assert_eq!(
        texts,
        [
            ("a".into(), Span::new(0, 1)),
            ("b[1]".into(), Span::new(2, 9)),
            ("c[x][y]".into(), Span::new(19, 26)),
        ]
    );
    assert!(Parser::new("").next_statement(&ctx).is_none());
    assert!(
        Parser::new("  (* only a comment *)\n")
            .next_statement(&ctx)
            .is_none()
    );
}

#[test]
fn line_break_before_bracket_ends_the_statement() {
    // Mathematica: f ⏎ [a] is an error at top level.
    let ctx = Contexts::default();
    let mut parser = Parser::new("f\n[a]");
    let first = parser.next_statement(&ctx).unwrap().unwrap();
    assert_eq!(full_form(&first.expr, &ctx).to_string(), "f");
    let e = parser.next_statement(&ctx).unwrap().unwrap_err();
    assert_eq!(e.kind(), &unexpected("`[`", "an expression"));
    assert_eq!(e.span(), Span::new(2, 3));
    // The parser stops after an error.
    assert!(parser.next_statement(&ctx).is_none());
}

#[test]
fn incomplete_input() {
    for (src, what, span) in [
        ("f[a", Unclosed::Bracket, Span::new(1, 3)),
        ("f[", Unclosed::Bracket, Span::new(1, 2)),
        ("f[a,", Unclosed::Bracket, Span::new(1, 4)),
        ("{a, f[b", Unclosed::Bracket, Span::new(5, 7)),
        ("{a,\n b", Unclosed::Brace, Span::new(0, 6)),
        ("f[\"abc", Unclosed::String, Span::new(2, 6)),
        ("f[a (* b", Unclosed::Comment, Span::new(4, 8)),
    ] {
        let e = error(src);
        assert_eq!(
            (e.kind(), e.span()),
            (&ErrorKind::Incomplete(what), span),
            "{src:?}"
        );
        assert!(e.is_incomplete());
    }
}

#[test]
fn errors() {
    for (src, kind, span) in [
        ("f[a}", unexpected("`}`", "`,` or `]`"), Span::new(3, 4)),
        ("{a]", unexpected("`]`", "`,` or `}`"), Span::new(2, 3)),
        (")", unexpected("`)`", "an expression"), Span::new(0, 1)),
        (
            "a b",
            unexpected("`b`", "the end of the statement"),
            Span::new(2, 3),
        ),
        ("f[a b]", unexpected("`b`", "`,` or `]`"), Span::new(4, 5)),
        (
            "",
            unexpected("the end of the input", "an expression"),
            Span::new(0, 0),
        ),
        (
            "a\nb",
            unexpected("a second statement", "the end of the input"),
            Span::new(2, 3),
        ),
        (
            "f[[1]]",
            unexpected("`[[`", "the end of the statement"),
            Span::new(1, 3),
        ),
        (
            "x_",
            unexpected("a pattern", "an expression"),
            Span::new(0, 2),
        ),
    ] {
        let e = error(src);
        assert_eq!((e.kind(), e.span()), (&kind, span), "{src:?}");
        assert!(!e.is_incomplete());
    }
    assert_eq!(error("f[a}").to_string(), "expected `,` or `]`, found `}`");
    // Lexer errors come through unchanged.
    assert_eq!(error("f[16^^fg]").span(), Span::new(2, 8));
}

#[test]
fn nesting_limit() {
    // Runs on a test thread with Rust's default 2 MiB stack, so this also
    // checks that the limit fits there in a debug build.
    let nested = |depth: usize| format!("{}x{}", "f[".repeat(depth), "]".repeat(depth));
    assert!(parse(&nested(MAX_DEPTH), &Contexts::default()).is_ok());
    let e = error(&nested(MAX_DEPTH + 1));
    assert_eq!(e.kind(), &ErrorKind::TooDeep);
    assert_eq!(e.span(), Span::new(2 * MAX_DEPTH + 1, 2 * MAX_DEPTH + 2));
    let braces = format!("{}{}", "{".repeat(MAX_DEPTH + 1), "}".repeat(MAX_DEPTH + 1));
    assert_eq!(error(&braces).kind(), &ErrorKind::TooDeep);
    // Long heads such as f[a][b][c]... are a loop, not nesting.
    let curried = format!("f{}", "[a]".repeat(10 * MAX_DEPTH));
    assert!(parse(&curried, &Contexts::default()).is_ok());
}
