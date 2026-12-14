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
    assert_eq!(ff("f[a b,]"), "f[Times[a, b], Null]");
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
fn associations() {
    // Mathematica (checked 2026-12-14): `<|...|>` reads as the normal
    // expression `Association[...]`, which evaluating makes an association;
    // it is an operand like `{...}`, in products too.
    for (src, full_form) in [
        (
            "<|a -> 1, b :> 2|>",
            "Association[Rule[a, 1], RuleDelayed[b, 2]]",
        ),
        ("<||>", "Association[]"),
        ("<| |>", "Association[]"),
        ("<|a, b|>", "Association[a, b]"),
        ("<|<|a -> 1|>|>", "Association[Association[Rule[a, 1]]]"),
        ("<|a -> 1|>[a]", "Association[Rule[a, 1]][a]"),
        ("x<|a->1|>", "Times[x, Association[Rule[a, 1]]]"),
        ("2<|a->1|>", "Times[2, Association[Rule[a, 1]]]"),
        (
            "<|a->1|> <|b->2|>",
            "Times[Association[Rule[a, 1]], Association[Rule[b, 2]]]",
        ),
        ("<|a->1|>2", "Times[Association[Rule[a, 1]], 2]"),
        (
            "<|a->1|>.<|b->2|>",
            "Dot[Association[Rule[a, 1]], Association[Rule[b, 2]]]",
        ),
        ("f@<|a->1|>", "f[Association[Rule[a, 1]]]"),
        ("<|a->1|>&", "Function[Association[Rule[a, 1]]]"),
        ("<|a->b|c|>", "Association[Rule[a, Alternatives[b, c]]]"),
        ("<|a->b||c|>", "Association[Rule[a, Or[b, c]]]"),
    ] {
        assert_eq!(ff(src), full_form, "{src}");
    }
    // Mathematica: an empty argument is `Null`, with a warning.
    let (text, warnings) = warned("<|a -> 1, |>");
    assert_eq!(text, "Association[Rule[a, 1], Null]");
    assert_eq!(warnings.len(), 1);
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
fn names_resolve_in_each_statement() {
    // A statement remembers what its names mean; the next statement, read
    // with other contexts, resolves them again.
    let a = Contexts::new("NamesA`", ["System`"]).unwrap();
    let b = Contexts::new("NamesB`", ["System`"]).unwrap();
    let id = |name: &str| Expr::symbol(SymbolId::intern(name).unwrap());
    let mut parser = Parser::new("{x, Plus, x}\n{x, Plus}");
    let first = parser.next_statement(&a).unwrap().unwrap().expr;
    let (x, plus) = (id("NamesA`x"), id("System`Plus"));
    assert_eq!(
        first,
        Expr::normal(system::List, [x.clone(), plus.clone(), x])
    );
    let second = parser.next_statement(&b).unwrap().unwrap().expr;
    assert_eq!(second, Expr::normal(system::List, [id("NamesB`x"), plus]));
}

#[test]
fn line_breaks_end_complete_statements() {
    // Mathematica: outside brackets, a line break ends the statement when
    // what comes before is complete; f ⏎ [a] is an error.
    let ctx = Contexts::default();
    for (src, statements) in [
        ("a\n+b", &["a", "Plus[b]"][..]),
        ("a\n-b", &["a", "Times[-1, b]"]),
        ("a b\nc", &["Times[a, b]", "c"]),
        ("2\n3", &["2", "3"]),
        ("a!\nb", &["Factorial[a]", "b"]),
        ("a\n(b)", &["a", "b"]),
        ("a\n{b}", &["a", "List[b]"]),
        ("a\n!b", &["a", "Not[b]"]),
        ("a +\nb\nc", &["Plus[a, b]", "c"]),
        ("-\na", &["Times[-1, a]"]),
        ("(a\n+ b)\n- c", &["Plus[a, b]", "Times[-1, c]"]),
        // Mathematica: `a;` is complete, so a line break ends it.
        ("a;\nb", &["CompoundExpression[a, Null]", "b"]),
        ("a>>b.m\nc", &["Put[a, \"b.m\"]", "c"]),
        ("a;;\nb", &["Span[a, All]", "b"]),
        ("<<a.m\nb", &["Get[\"a.m\"]", "b"]),
    ] {
        let mut parser = Parser::new(src);
        let mut texts = Vec::new();
        while let Some(statement) = parser.next_statement(&ctx) {
            texts.push(full_form(&statement.unwrap().expr, &ctx).to_string());
        }
        assert_eq!(texts, statements, "{src:?}");
    }
    for (src, found, span) in [
        ("f\n[a]", "`[`", Span::new(2, 3)),
        ("a\n*b", "`*`", Span::new(2, 3)),
        ("a\n== b", "`==`", Span::new(2, 4)),
    ] {
        let mut parser = Parser::new(src);
        assert!(parser.next_statement(&ctx).unwrap().is_ok());
        let e = parser.next_statement(&ctx).unwrap().unwrap_err();
        assert_eq!(
            (e.kind(), e.span()),
            (&unexpected(found, "an expression"), span)
        );
        // The parser stops after an error.
        assert!(parser.next_statement(&ctx).is_none());
    }
}

#[test]
fn incomplete_input() {
    for (src, what, span) in [
        ("f[a", Unclosed::Bracket, Span::new(1, 3)),
        ("f[", Unclosed::Bracket, Span::new(1, 2)),
        ("f[a,", Unclosed::Bracket, Span::new(1, 4)),
        ("{a, f[b", Unclosed::Bracket, Span::new(5, 7)),
        ("{a,\n b", Unclosed::Brace, Span::new(0, 6)),
        ("(a + b", Unclosed::Paren, Span::new(0, 6)),
        ("f[(a +", Unclosed::Paren, Span::new(2, 6)),
        ("f[\"abc", Unclosed::String, Span::new(2, 6)),
        ("f[a (* b", Unclosed::Comment, Span::new(4, 8)),
        // An operator waiting for its operand: the REPL reads another line.
        ("a +", Unclosed::Operator, Span::new(2, 3)),
        ("a ==  ", Unclosed::Operator, Span::new(2, 6)),
        ("-", Unclosed::Operator, Span::new(0, 1)),
        ("a^-", Unclosed::Operator, Span::new(2, 3)),
        ("!", Unclosed::Operator, Span::new(0, 1)),
        ("x:", Unclosed::Operator, Span::new(1, 2)),
        ("f /: g", Unclosed::Operator, Span::new(5, 6)),
        ("a ->", Unclosed::Operator, Span::new(2, 4)),
        ("a[[1", Unclosed::Part, Span::new(1, 4)),
        ("a[[1]", Unclosed::Part, Span::new(1, 5)),
        ("a~f", Unclosed::Operator, Span::new(2, 3)),
        ("<<", Unclosed::Operator, Span::new(0, 2)),
        ("f::", Unclosed::Operator, Span::new(1, 3)),
        ("∂_x", Unclosed::Operator, Span::new(3, 5)),
        ("<|a -> 1", Unclosed::Association, Span::new(0, 8)),
        ("<|a -> 1,", Unclosed::Association, Span::new(0, 9)),
        ("x<|y", Unclosed::Association, Span::new(1, 4)),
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
        ("<|a}", unexpected("`}`", "`,` or `|>`"), Span::new(3, 4)),
        ("{a|>", unexpected("`|>`", "`,` or `}`"), Span::new(2, 4)),
        // Mathematica: syntax errors too.
        (
            "<|a -> 1|>|>",
            unexpected("`|>`", "the end of the statement"),
            Span::new(10, 12),
        ),
        (
            "{<|a -> 1|}",
            unexpected("`}`", "an expression"),
            Span::new(10, 11),
        ),
        ("(a]", unexpected("`]`", "`)`"), Span::new(2, 3)),
        ("(a, b)", unexpected("`,`", "`)`"), Span::new(2, 3)),
        ("()", unexpected("`)`", "an expression"), Span::new(1, 2)),
        (")", unexpected("`)`", "an expression"), Span::new(0, 1)),
        (
            "a)",
            unexpected("`)`", "the end of the statement"),
            Span::new(1, 2),
        ),
        (
            "a + * b",
            unexpected("`*`", "an expression"),
            Span::new(4, 5),
        ),
        (
            "a == == b",
            unexpected("`==`", "an expression"),
            Span::new(5, 7),
        ),
        (
            "a +, b",
            unexpected("`,`", "an expression"),
            Span::new(3, 4),
        ),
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
            "a[[1,]]",
            unexpected("`]`", "an expression"),
            Span::new(5, 6),
        ),
        ("a[[1])", unexpected("`)`", "a second `]`"), Span::new(5, 6)),
        ("a~f+g~b", unexpected("`+`", "`~`"), Span::new(3, 4)),
        (
            "f::1",
            unexpected("a number", "a message name"),
            Span::new(3, 4),
        ),
        (
            "a>>b >>c",
            unexpected("`>>`", "the end of the `>>`"),
            Span::new(5, 7),
        ),
        (
            "a>>b>>c",
            unexpected("`>`", "the end of the file name"),
            Span::new(4, 5),
        ),
        (
            "<<a(b)",
            unexpected("`(`", "the end of the file name"),
            Span::new(3, 4),
        ),
        ("<<;", unexpected("`;`", "a file name"), Span::new(2, 3)),
        (
            r"\[PartialD]x",
            unexpected("`x`", "`_x` or `_{x, y}` after `∂`"),
            Span::new(11, 12),
        ),
        ("∂_{} f", unexpected("`}`", "a variable"), Span::new(5, 6)),
        (
            "∂_ x",
            unexpected("`x`", "a variable, or `{`, after `∂_`"),
            Span::new(5, 6),
        ),
        (":a", unexpected("`:`", "an expression"), Span::new(0, 1)),
        (
            "f[a]:b",
            unexpected("`:`", "the end of the statement"),
            Span::new(4, 5),
        ),
        (
            "a?b?c",
            unexpected("`?`", "an operator other than a second `?`"),
            Span::new(3, 4),
        ),
        (
            "f/:g)",
            unexpected("`)`", "`=`, `:=` or `=.`"),
            Span::new(4, 5),
        ),
        (
            "x_.:a",
            unexpected("`:`", "the end of the statement"),
            Span::new(3, 4),
        ),
    ] {
        let e = error(src);
        assert_eq!((e.kind(), e.span()), (&kind, span), "{src:?}");
        assert!(!e.is_incomplete());
    }
    assert_eq!(error("f[a}").to_string(), "expected `,` or `]`, found `}`");
    assert_eq!(
        error("a +").to_string(),
        "the input ends before the operator is complete"
    );
    // Lexer errors come through unchanged.
    assert_eq!(error("f[16^^fg]").span(), Span::new(2, 8));
}

/// A source, its `FullForm`, and the spans of its warnings.
type WarningCase = (&'static str, &'static str, &'static [(usize, usize)]);

/// The one statement in `src`, its `FullForm` and its warnings.
fn warned(src: &str) -> (String, Vec<(WarningKind, Span)>) {
    let ctx = Contexts::default();
    let mut parser = Parser::new(src);
    let statement = parser.next_statement(&ctx).unwrap().unwrap();
    assert!(parser.next_statement(&ctx).is_none(), "{src:?}");
    let warnings = statement
        .warnings
        .iter()
        .map(|w| (w.kind(), w.span()))
        .collect();
    (full_form(&statement.expr, &ctx).to_string(), warnings)
}

#[test]
fn empty_arguments_warn() {
    // Mathematica: Syntax::com, and the same expressions. The span is the
    // place of the missing argument.
    use WarningKind::EmptyArgument as E;
    let cases: &[WarningCase] = &[
        ("f[a,]", "f[a, Null]", &[(4, 4)]),
        ("f[,a]", "f[Null, a]", &[(2, 2)]),
        ("f[a, , b]", "f[a, Null, b]", &[(4, 5)]),
        ("{,}", "List[Null, Null]", &[(1, 1), (2, 2)]),
        ("f[a][,]", "f[a][Null, Null]", &[(5, 5), (6, 6)]),
        ("∂_{x,} f", "D[f, x, Null]", &[(7, 7)]),
        ("f[g[,]]", "f[g[Null, Null]]", &[(4, 4), (5, 5)]),
    ];
    for &(src, expected, spans) in cases {
        let spans: Vec<_> = spans.iter().map(|&(a, b)| (E, Span::new(a, b))).collect();
        assert_eq!(warned(src), (expected.to_string(), spans), "{src:?}");
    }
    for src in ["f[]", "{}", "f[a, b]", "a[[1]]"] {
        assert_eq!(warned(src).1, [], "{src:?}");
    }
}

#[test]
fn line_break_products_warn() {
    // Deviation 6: Mathematica reads these the same, without a warning.
    // The span runs from the end of one factor to the start of the next.
    use WarningKind::LineBreakProduct as L;
    let cases: &[WarningCase] = &[
        ("(a\nb)", "Times[a, b]", &[(2, 3)]),
        ("f[a\n  b]", "f[Times[a, b]]", &[(3, 6)]),
        ("{a\n(b)}", "List[Times[a, b]]", &[(2, 3)]),
        ("(a b\nc)", "Times[a, b, c]", &[(4, 5)]),
        ("(a\nb\nc)", "Times[a, b, c]", &[(2, 3), (4, 5)]),
        ("(2\nx)", "Times[2, x]", &[(2, 3)]),
        (
            "(x_\ny_)",
            "Times[Pattern[x, Blank[]], Pattern[y, Blank[]]]",
            &[(3, 4)],
        ),
        ("(a\n%)", "Times[a, Out[]]", &[(2, 3)]),
        ("(a\n#)", "Times[a, Slot[1]]", &[(2, 3)]),
        ("(a\n\"s\")", "Times[a, \"s\"]", &[(2, 3)]),
        ("(a\n<<b)", "Times[a, Get[\"b\"]]", &[(2, 3)]),
        ("(a + b\nc)", "Plus[a, Times[b, c]]", &[(6, 7)]),
        ("(a (* c *)\nb)", "Times[a, b]", &[(2, 11)]),
        ("(a\r\nb)", "Times[a, b]", &[(2, 4)]),
    ];
    for &(src, expected, spans) in cases {
        let spans: Vec<_> = spans.iter().map(|&(a, b)| (L, Span::new(a, b))).collect();
        assert_eq!(warned(src), (expected.to_string(), spans), "{src:?}");
    }
    // No warning: an explicit `*`, an operator, a call, a product on one
    // line, and a line break that ends the statement.
    for (src, expected) in [
        ("(a\n*b)", "Times[a, b]"),
        ("(a*\nb)", "Times[a, b]"),
        ("(a\n-b)", "Plus[a, Times[-1, b]]"),
        ("(a\n+b)", "Plus[a, b]"),
        ("(a\n[b])", "a[b]"),
        ("(a\n!b)", "Times[Factorial[a], b]"),
        ("(a\n++b)", "Times[Increment[a], b]"),
        ("(a;;b\n;;c)", "Span[a, b, c]"),
        ("(a\n;;b)", "Span[a, b]"),
        ("(a b)", "Times[a, b]"),
    ] {
        assert_eq!(warned(src), (expected.to_string(), vec![]), "{src:?}");
    }
    let ctx = Contexts::default();
    let mut parser = Parser::new("a\nb");
    for _ in 0..2 {
        assert_eq!(parser.next_statement(&ctx).unwrap().unwrap().warnings, []);
    }
}

#[test]
fn warnings_belong_to_their_statement() {
    let ctx = Contexts::default();
    let mut parser = Parser::new("f[a,]\ng[b]\n(c\nd); h[,]");
    let mut next = || {
        let statement = parser.next_statement(&ctx).unwrap().unwrap();
        let warnings: Vec<_> = statement
            .warnings
            .iter()
            .map(|w| (w.kind(), w.span()))
            .collect();
        warnings
    };
    assert_eq!(next(), [(WarningKind::EmptyArgument, Span::new(4, 4))]);
    assert_eq!(next(), []);
    assert_eq!(
        next(),
        [
            (WarningKind::LineBreakProduct, Span::new(13, 14)),
            (WarningKind::EmptyArgument, Span::new(20, 20)),
            (WarningKind::EmptyArgument, Span::new(21, 21)),
        ]
    );
    // An error drops the statement and its warnings.
    let mut parser = Parser::new("f[a,] +)");
    assert!(parser.next_statement(&ctx).unwrap().is_err());
    // `parse` gives the expression alone.
    assert_eq!(ff("f[a,]"), "f[a, Null]");
}

#[test]
fn warning_messages() {
    let ctx = Contexts::default();
    let src = "f[x,\n  a\n  b]";
    let statement = Parser::new(src).next_statement(&ctx).unwrap().unwrap();
    let shown: Vec<String> = statement
        .warnings
        .iter()
        .map(|w| {
            let (line, column) = w.span().line_col(src);
            let (symbol, tag) = w.kind().message_name();
            format!("{line}:{column} {symbol}::{tag}: {w}")
        })
        .collect();
    assert_eq!(
        shown,
        [
            "2:4 Syntax::newl: the line break between these factors reads as multiplication; \
             write `*` if a product is meant"
        ]
    );
    let statement = Parser::new("{a,}").next_statement(&ctx).unwrap().unwrap();
    let w = statement.warnings[0];
    assert_eq!(w.kind().message_name(), ("Syntax", "com"));
    assert_eq!(w.to_string(), "an argument is left out and reads as `Null`");
}

#[test]
fn nesting_limit() {
    // Runs on a test thread with Rust's default 2 MiB stack, so this also
    // checks that the limit fits there in a debug build. Each shape nests
    // `depth` operands inside each other.
    type Shape = fn(usize) -> String;
    let shapes: [(Shape, usize); 13] = [
        (|n| format!("{}f", "∂_x ".repeat(n)), 1),
        (|n| format!("{}x{}", "a[[".repeat(n), "]]".repeat(n)), 1),
        (|n| format!("{}x", "++".repeat(n)), 1),
        (|n| format!("{}x", "a->".repeat(n)), 1),
        (|n| format!("{}x", "f@".repeat(n)), 1),
        (|n| format!("{}x{}", "f[".repeat(n), "]".repeat(n)), 1),
        (|n| format!("{}x{}", "{".repeat(n), "}".repeat(n)), 1),
        (|n| format!("{}x{}", "(".repeat(n), ")".repeat(n)), 1),
        (|n| format!("{}x", "- ".repeat(n)), 1),
        (|n| format!("{}x", "a^".repeat(n)), 1),
        // Two operands per level: `b (...)` inside `a - ...`.
        (
            |n| format!("{}x{}", "a - b (".repeat(n / 2), ")".repeat(n / 2)),
            2,
        ),
        (|n| format!("{}x{}", "∂_{".repeat(n), "} f".repeat(n)), 1),
        (
            |n| format!("{}x{}", "a;;b;;(".repeat(n / 2), ")".repeat(n / 2)),
            2,
        ),
    ];
    for (shape, per_level) in shapes {
        let ok = shape(MAX_DEPTH);
        assert!(parse(&ok, &Contexts::default()).is_ok(), "{}", &ok[..20]);
        // Recording spans takes no more stack.
        let mut parser = Parser::new(&ok).with_spans();
        let statement = parser.next_statement(&Contexts::default()).unwrap();
        assert!(statement.is_ok(), "{}", &ok[..20]);
        let e = error(&shape(MAX_DEPTH + per_level));
        assert_eq!(e.kind(), &ErrorKind::TooDeep, "{}", &ok[..20]);
    }
    // The span is where the operand that goes too deep starts.
    let e = error(&format!("{}x", "f[".repeat(MAX_DEPTH + 1)));
    assert_eq!(e.span(), Span::new(2 * MAX_DEPTH + 2, 2 * MAX_DEPTH + 3));
    // The deepest nesting of each shape Mathematica's parser reads (checked
    // 2026-12-10) reads here too.
    for (open, close, n) in [
        ("(", ")", 509),
        ("{", "}", 509),
        ("f[", "]", 254),
        ("a + b*(", ")", 169),
        ("a b (", ")", 254),
        ("a;;b;;(", ")", 254),
        ("x:(", ")", 169),
        ("- ", "", 510),
        ("a->", "", 255),
    ] {
        let src = format!("{}x{}", open.repeat(n), close.repeat(n));
        assert!(parse(&src, &Contexts::default()).is_ok(), "{open:?} {n}");
    }
    // Runs are loops, not nesting: f[a][b][c]..., a + b + c + ...
    let curried = format!("f{}", "[a]".repeat(10 * MAX_DEPTH));
    assert!(parse(&curried, &Contexts::default()).is_ok());
    let sum = vec!["a"; 10 * MAX_DEPTH].join(" - 2 b ");
    assert!(parse(&sum, &Contexts::default()).is_ok());
}

mod properties {
    use proptest::prelude::*;

    use super::*;

    /// Text made of the pieces operators are written with.
    fn soup() -> impl Strategy<Value = String> {
        let piece = proptest::sample::select(&[
            "a", "b", "2", "1.5", "\"s\"", " ", "\n", "+", "-", "*", "/", "^", "!", "!!", ".",
            "**", "<>", "==", "!=", "<", "<=", ">", ">=", "===", "=!=", "&&", "||", "(", ")", "[",
            "]", "{", "}", ",", "f[", "_", "x_", "x__h", "_.", "#", "##2", "%", ":", "?", "->",
            ":>", "/.", "//.", "=", ":=", "^=", "=.", "+=", "&", "//", "@", "/@", "@@", "@@@", "|",
            "..", "...", "/;", "~~", "|->", "/:", "@*", "/*", "[[", "]]", ";;", ";", "::", "'",
            "~", "++", "--", "<->", "<<a", ">>b", "∈", "∂", "∂_x", "∂_{",
        ]);
        proptest::collection::vec(piece, 0..24).prop_map(|pieces| pieces.concat())
    }

    proptest! {
        /// Never panics; whatever reads, its FullForm reads back the same.
        #[test]
        fn operator_soup(src in soup()) {
            let ctx = Contexts::default();
            let mut parser = Parser::new(&src);
            while let Some(Ok(statement)) = parser.next_statement(&ctx) {
                // A warning points at the blanks between two tokens of the
                // statement (the soup has no comments).
                for w in &statement.warnings {
                    let span = w.span();
                    prop_assert!(statement.span.start <= span.start && span.end <= statement.span.end);
                    let gap = &src[span.start..span.end];
                    prop_assert!(gap.trim().is_empty(), "{:?}: {:?}", src, w);
                    if w.kind() == WarningKind::LineBreakProduct {
                        prop_assert!(gap.contains('\n'), "{:?}: {:?}", src, w);
                    }
                }
                let text = full_form(&statement.expr, &ctx).to_string();
                let back = parse(&text, &ctx).map_err(|e| TestCaseError::fail(format!("{text}: {e}")))?;
                prop_assert_eq!(back, statement.expr, "{:?} -> {}", src, text);
            }
        }
    }
}

/// Each node with a span, in the order read, as `InputForm => text`.
fn spans(src: &str) -> Vec<String> {
    let ctx = Contexts::default();
    let parsed = Parser::new(src)
        .with_spans()
        .next_statement(&ctx)
        .unwrap()
        .unwrap();
    // The whole statement is a node, unless parentheses are around it.
    let root = parsed.spans.get(&parsed.expr).unwrap();
    assert!(root == parsed.span || src.starts_with('('), "{src}");
    parsed
        .spans
        .iter()
        .map(|(node, span)| {
            let form = crate::print::input_form(node, &ctx).to_string();
            format!("{form} => {}", &src[span.start..span.end])
        })
        .collect()
}

#[test]
fn spans_of_written_nodes() {
    let cases: &[(&str, &[&str])] = &[
        (
            "f[x, y]",
            &["f => f", "x => x", "y => y", "f[x, y] => f[x, y]"],
        ),
        // Parentheses only group; `Times`, the product's head, is not
        // written.
        (
            "(a + b) c",
            &[
                "a => a",
                "b => b",
                "a + b => a + b",
                "c => c",
                "(a + b)*c => (a + b) c",
            ],
        ),
        ("((x))", &["x => x"]),
        // A sign written in front is part of the node.
        ("-x", &["x => x", "-x => -x"]),
        ("-2", &["-2 => -2"]),
        ("- -x", &["x => x", "-x => -x", "-(-x) => - -x"]),
        ("-x y", &["x => x", "y => y", "-x*y => -x y"]),
        ("x^-2", &["x => x", "-2 => -2", "x^(-2) => x^-2"]),
        // The node of a sign ends after the parentheses of its operand.
        ("-(x)", &["x => x", "-x => -(x)"]),
        ("-(-1)", &["-1 => -1", "-(-1) => -(-1)"]),
        (
            "-(-1)[]",
            &["-1 => -1", "(-1)[] => (-1)[]", "-(-1)[] => -(-1)[]"],
        ),
        // The minus of a sum is the sum's: `Times[-1, b]` and `-2` are not
        // written.
        ("a - b", &["a => a", "b => b", "a - b => a - b"]),
        ("a - 2", &["a => a", "a - 2 => a - 2"]),
        (
            "a - x y",
            &["a => a", "x => x", "y => y", "a - x*y => a - x y"],
        ),
        ("a + +b", &["a => a", "b => b", "a + b => a + +b"]),
        // `Blank[]` and the `Null` of an empty argument are not written.
        ("x_", &["x_ => x_"]),
        (
            "x:_Integer:0",
            &[
                "x => x",
                "_Integer => _Integer",
                "0 => 0",
                "x_Integer:0 => x:_Integer:0",
            ],
        ),
        ("f[a, ]", &["f => f", "a => a", "f[a, Null] => f[a, ]"]),
        (
            "{1, <|a -> 2|>}",
            &[
                "1 => 1",
                "a => a",
                "2 => 2",
                "a -> 2 => a -> 2",
                "Association[a -> 2] => <|a -> 2|>",
                "{1, Association[a -> 2]} => {1, <|a -> 2|>}",
            ],
        ),
        (
            "f'[x]",
            &[
                "f => f",
                "Derivative[1][f] => f'",
                "x => x",
                "Derivative[1][f][x] => f'[x]",
            ],
        ),
        ("a // f", &["a => a", "f => f", "f[a] => a // f"]),
        ("a; b;", &["a => a", "b => b", "a; b; => a; b;"]),
        (
            "a < b <= c",
            &[
                "a => a",
                "b => b",
                "c => c",
                "Inequality[a, Less, b, LessEqual, c] => a < b <= c",
            ],
        ),
        (
            "f[x][y]",
            &[
                "f => f",
                "x => x",
                "f[x] => f[x]",
                "y => y",
                "f[x][y] => f[x][y]",
            ],
        ),
        (
            "e[[1, ;;]]",
            &[
                "e => e",
                "1 => 1",
                "1 ;; All => ;;",
                "e[[1,1 ;; All]] => e[[1, ;;]]",
            ],
        ),
        ("#1 &", &["#1 => #1", "#1 & => #1 &"]),
    ];
    for (src, expected) in cases {
        assert_eq!(spans(src), *expected, "{src}");
    }
}

#[test]
fn spans_belong_to_their_statement() {
    let ctx = Contexts::default();
    let src = "f[x]\n{y,\n  αβ + z}";
    let mut parser = Parser::new(src).with_spans();
    let first = parser.next_statement(&ctx).unwrap().unwrap();
    let second = parser.next_statement(&ctx).unwrap().unwrap();
    assert_eq!(first.spans.len(), 3);
    assert_eq!(second.spans.len(), 5);
    // Offsets count from the start of the source, as statement spans do.
    let sum = &second.expr.args()[1];
    let span = second.spans.get(sum).unwrap();
    assert_eq!(&src[span.start..span.end], "αβ + z");
    assert_eq!(span.line_col(src), (3, 3));
    // A node of one statement has no span in the other's table.
    assert_eq!(second.spans.get(&first.expr), None);
    // Without `with_spans`, nothing is recorded.
    let plain = Parser::new(src).next_statement(&ctx).unwrap().unwrap();
    assert!(plain.spans.is_empty());
    assert_eq!(plain.spans.get(&plain.expr), None);
    assert_eq!(format!("{:?}", plain.spans), "{}");
}
