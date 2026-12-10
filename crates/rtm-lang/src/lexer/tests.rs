// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lexer tests. Expected tokens marked "Mathematica" were checked with
//! Mathematica 2026-12-09 (`ToExpression[s, InputForm, HoldComplete]`).

use proptest::prelude::*;
use rtm_num::ParseNumberError;

use super::*;

/// All tokens of `src` up to the end, panicking on an error.
fn tokens(src: &str) -> Vec<Token<'_>> {
    let mut lexer = Lexer::new(src);
    let mut out = Vec::new();
    loop {
        let token = lexer
            .next_token()
            .unwrap_or_else(|e| panic!("{src:?}: {e}"));
        if token.kind == TokenKind::Eof {
            return out;
        }
        out.push(token);
    }
}

fn kinds(src: &str) -> Vec<TokenKind<'_>> {
    tokens(src).into_iter().map(|t| t.kind).collect()
}

/// The first error in `src`, panicking if there is none.
fn error(src: &str) -> ParseError {
    let mut lexer = Lexer::new(src);
    loop {
        match lexer.next_token() {
            Ok(t) if t.kind == TokenKind::Eof => panic!("{src:?}: no error"),
            Ok(_) => {}
            Err(e) => return e,
        }
    }
}

fn sym(name: &str) -> TokenKind<'_> {
    TokenKind::Symbol(Cow::Borrowed(name))
}

fn num(literal: &str) -> TokenKind<'static> {
    TokenKind::Number(literal.parse().unwrap())
}

fn string(s: &str) -> TokenKind<'_> {
    TokenKind::String(Cow::Borrowed(s))
}

fn op(op: Op) -> TokenKind<'static> {
    TokenKind::Op(op)
}

fn blank<'a>(
    name: Option<&'a str>,
    kind: BlankKind,
    head: Option<&'a str>,
    optional: bool,
) -> TokenKind<'a> {
    TokenKind::Blank(Blank {
        name: name.map(Cow::Borrowed),
        kind,
        head: head.map(Cow::Borrowed),
        optional,
    })
}

fn int(n: i64) -> Integer {
    Integer::from(n)
}

// --- Symbols ---------------------------------------------------------------

#[test]
fn symbols() {
    for name in [
        "x", "x$1", "$x", "$", "Sin", "a`b`c", "`b", "αβ", "aπ", "πa", "xⅈ",
    ] {
        assert_eq!(kinds(name), [sym(name)], "{name}");
    }
    // Plain names borrow from the source.
    assert!(matches!(
        &kinds("abc")[0],
        TokenKind::Symbol(Cow::Borrowed("abc"))
    ));
}

#[test]
fn escapes_in_names() {
    // Mathematica: a\:03b1 is the symbol aα.
    assert_eq!(kinds(r"x\[Alpha]2"), [sym("xα2")]);
    assert_eq!(kinds(r"a\:03b1"), [sym("aα")]);
    assert_eq!(kinds(r"\[CurlyPhi]\[Phi]"), [sym("φϕ")]);
    assert_eq!(kinds(r"\.41b"), [sym("Ab")]);
    assert_eq!(kinds(r"\:03b1b"), [sym("αb")]); // four digits, no more
    // Mathematica: a backslash at the end of a line joins the lines, even
    // inside a name.
    let joined = kinds("ab\\\ncd");
    assert_eq!(joined, [sym("abcd")]);
    assert!(matches!(&joined[0], TokenKind::Symbol(Cow::Owned(_))));
    assert_eq!(kinds("ab\\\r\ncd"), [sym("abcd")]);
}

#[test]
fn letter_like_symbols() {
    // Mathematica: alone they are built-in symbols, inside names letters.
    assert_eq!(kinds("π"), [sym("System`Pi")]);
    assert_eq!(kinds(r"\[Pi]"), [sym("System`Pi")]);
    assert_eq!(kinds(r"2\[Pi]"), [num("2"), sym("System`Pi")]);
    assert_eq!(kinds(r"a\[Pi]"), [sym("aπ")]);
    assert_eq!(kinds(r"\[ImaginaryI]"), [sym("System`I")]);
    assert_eq!(kinds("ⅈ"), [sym("System`I")]);
    assert_eq!(kinds("\u{F74E}"), [sym("System`I")]);
    assert_eq!(kinds(r"\[ExponentialE]"), [sym("System`E")]);
    assert_eq!(kinds("ⅇ"), [sym("System`E")]);
    assert_eq!(kinds("∞"), [sym("System`Infinity")]);
    assert_eq!(kinds(r"\[Infinity]"), [sym("System`Infinity")]);
    assert_eq!(kinds("°"), [sym("System`Degree")]);
    // Difference from Mathematica, where a∞b is one symbol.
    assert_eq!(kinds("a∞b"), [sym("a"), sym("System`Infinity"), sym("b")]);
}

#[test]
fn bad_names_and_characters() {
    // Mathematica: a` is a syntax error.
    for src in ["a`", "a`1", "``", "` b", "a`b`"] {
        assert_eq!(error(src).kind(), &ErrorKind::InvalidSymbol, "{src}");
    }
    // Mathematica: \[alpha] and \[Foo] are errors.
    assert_eq!(
        error(r"\[alpha]").kind(),
        &ErrorKind::UnknownNamedCharacter("alpha".into())
    );
    assert_eq!(
        error(r"x + \[Bullet]").kind(),
        &ErrorKind::UnknownNamedCharacter("Bullet".into())
    );
    assert_eq!(error(r"\[Alpha").kind(), &ErrorKind::InvalidEscape);
    assert_eq!(error(r"\:03b").kind(), &ErrorKind::InvalidEscape);
    assert_eq!(error(r"\:d800").kind(), &ErrorKind::InvalidEscape); // a surrogate
    assert_eq!(error(r"\q").kind(), &ErrorKind::InvalidEscape);
    assert_eq!(error(r"\:0031").kind(), &ErrorKind::InvalidEscape); // a digit
    assert_eq!(error(r"a \.2B b").kind(), &ErrorKind::InvalidEscape); // `+`
    assert_eq!(error(r"\(x\)").kind(), &ErrorKind::BoxSyntax);
    assert_eq!(error("€").kind(), &ErrorKind::UnexpectedCharacter('€'));
    assert_eq!(
        error("a \u{1} b").kind(),
        &ErrorKind::UnexpectedCharacter('\u{1}')
    );
}

// --- Numbers ---------------------------------------------------------------

#[test]
fn numbers() {
    for literal in [
        "0",
        "123",
        "12345678901234567890123456789",
        "1.5",
        ".5",
        "5.",
        "1`30",
        "1.5`30",
        "1.5`30.",
        "1.5`",
        "16^^FF",
        "16^^ff.8",
        "16^^1.8`5",
        "2^^101*^3",
        "1.2*^-5",
        "15*^3",
        "15*^+3",
        "1.5`30*^10",
    ] {
        assert_eq!(kinds(literal), [num(literal)], "{literal}");
    }
}

#[test]
fn number_boundaries() {
    use Op::*;
    // All Mathematica.
    assert_eq!(kinds("1..2"), [num("1"), op(DotDot), num("2")]);
    assert_eq!(kinds("1.5.2"), [num("1.5"), num(".2")]);
    assert_eq!(kinds("1.5`a"), [num("1.5`"), sym("a")]);
    assert_eq!(kinds("1.e5"), [num("1."), sym("e5")]);
    assert_eq!(kinds("2.5e3"), [num("2.5"), sym("e3")]);
    assert_eq!(kinds("1a"), [num("1"), sym("a")]);
    assert_eq!(kinds("a.5"), [sym("a"), num(".5")]);
    assert_eq!(kinds("a.b"), [sym("a"), op(Dot), sym("b")]);
    assert_eq!(kinds("x=.5"), [sym("x"), op(Equal), num(".5")]);
    assert_eq!(kinds("x=."), [sym("x"), op(EqualDot)]);
    assert_eq!(kinds("1/.5"), [num("1"), op(Slash), num(".5")]);
    assert_eq!(kinds("a/.b"), [sym("a"), op(SlashDot), sym("b")]);
    assert_eq!(kinds("a//.5"), [sym("a"), op(SlashSlash), num(".5")]);
    assert_eq!(kinds("a//.b"), [sym("a"), op(SlashSlashDot), sym("b")]);
    assert_eq!(kinds("1 .."), [num("1"), op(DotDot)]);
    assert_eq!(kinds("-2"), [op(Minus), num("2")]);
}

#[test]
fn numbers_split_over_lines() {
    // Mathematica writes long numbers with line continuations.
    assert_eq!(kinds("123\\\n456"), [num("123456")]);
    assert_eq!(kinds("1.5\\\n`30"), [num("1.5`30")]);
    assert_eq!(kinds("12.3\\\n45*^\\\n6"), [num("12.345*^6")]);
}

#[test]
fn names_split_or_escaped_mid_way() {
    // Plain ASCII is read byte by byte; anything else from where it starts.
    assert_eq!(kinds("ab\\\ncd e"), [sym("abcd"), sym("e")]);
    assert_eq!(kinds("ab\\\r\ncd"), [sym("abcd")]);
    assert_eq!(kinds("aéb c"), [sym("aéb"), sym("c")]);
    assert_eq!(kinds(r"a\[Beta]c\[Gamma]"), [sym("aβcγ")]);
    assert_eq!(kinds(r"a1\:03b2x"), [sym("a1βx")]);
    assert_eq!(kinds("x1y2$z`w3"), [sym("x1y2$z`w3")]);
}

#[test]
fn bad_numbers() {
    let number_error = |src| match error(src).kind() {
        ErrorKind::InvalidNumber(e) => *e,
        other => panic!("{src}: {other:?}"),
    };
    // Mathematica: 2*^x and 16^^fg are syntax errors.
    assert_eq!(number_error("2*^x"), ParseNumberError::Empty);
    assert_eq!(number_error("16^^fg"), ParseNumberError::InvalidDigit);
    assert_eq!(number_error("100^^1"), ParseNumberError::InvalidRadix(100));
    // Accuracy marks come with ball arithmetic (rtm-num, Phase 3).
    assert_eq!(number_error("1.5``3"), ParseNumberError::InvalidPrecision);
    let e = error("x + 16^^fg");
    assert_eq!(e.span(), Span::new(4, 10));
}

// --- Strings ---------------------------------------------------------------

#[test]
fn strings() {
    assert_eq!(kinds(r#""abc""#), [string("abc")]);
    assert!(matches!(
        &kinds(r#""abc""#)[0],
        TokenKind::String(Cow::Borrowed("abc"))
    ));
    assert_eq!(kinds(r#""""#), [string("")]);
    assert_eq!(kinds("\"a\nb\""), [string("a\nb")]);
    assert_eq!(
        kinds(r#""a\"b\\c\nd\te\rf\bg\fh""#),
        [string("a\"b\\c\nd\te\rf\u{8}g\u{C}h")]
    );
    // Mathematica's character codes for these were checked.
    assert_eq!(kinds(r#""x\[Alpha]""#), [string("xα")]);
    assert_eq!(kinds(r#""\:03B1\.41\|01F600""#), [string("αA😀")]);
    assert_eq!(kinds(r#""a\ b""#), [string("a b")]);
    assert_eq!(kinds(r#""a\'b""#), [string(r"a\'b")]);
    assert_eq!(kinds("\"a\\\nb\""), [string("ab")]);
    assert_eq!(kinds("\"a\\\r\nb\""), [string("ab")]);
    assert_eq!(kinds(r#""a\<b\>c""#), [string("abc")]);
    assert_eq!(kinds(r#""\!\(x\)""#), [string("\u{F7C1}\u{F7C9}x\u{F7C0}")]);
    assert_eq!(
        kinds(r#""(* not a comment *)""#),
        [string("(* not a comment *)")]
    );
    // Unknown named characters stay as text inside strings (RFC 0002).
    assert_eq!(
        kinds(r#""a \[Bullet] \[Alpha]""#),
        [string(r"a \[Bullet] α")]
    );
    assert_eq!(kinds(r#""\[alpha]""#), [string(r"\[alpha]")]);
}

#[test]
fn octal_escapes() {
    // Mathematica: exactly three octal digits; "\1" and "\18" are errors.
    assert_eq!(kinds(r#""a\001b\101\400""#), [string("a\u{1}bA\u{100}")]);
    for src in [r#""\1""#, r#""\18""#, r#""\01""#] {
        assert_eq!(error(src).kind(), &ErrorKind::InvalidEscape, "{src}");
    }
    assert_eq!(error(r#""ab\9""#).span(), Span::new(3, 5));
}

#[test]
fn bad_strings() {
    // Mathematica: "a\qb" is an error.
    let e = error(r#""a\qb""#);
    assert_eq!(
        (e.kind(), e.span()),
        (&ErrorKind::InvalidEscape, Span::new(2, 4))
    );
    // A malformed escape is still an error, known name or not.
    assert_eq!(error(r#""\[alpha"#).kind(), &ErrorKind::InvalidEscape);
    for src in ["\"abc", "x = \"abc\\\"", "\"a\\", "\"a\\\n"] {
        let e = error(src);
        assert_eq!(
            e.kind(),
            &ErrorKind::Incomplete(Unclosed::String),
            "{src:?}"
        );
        assert!(e.is_incomplete());
    }
    assert_eq!(error("x = \"abc").span(), Span::new(4, 8));
}

// --- Whitespace, comments, line breaks -------------------------------------

#[test]
fn trivia() {
    let t = tokens("a (* c *) b");
    assert_eq!(
        t.iter().map(|t| &t.kind).collect::<Vec<_>>(),
        [&sym("a"), &sym("b")]
    );
    assert!(!t[0].space_before && t[1].space_before && !t[1].newline_before);

    assert_eq!(kinds("(* (* nested *) still *) x"), [sym("x")]);
    assert_eq!(kinds("(**)x"), [sym("x")]);

    // Mathematica: a line break inside a comment does not end a statement.
    assert!(!tokens("a (*\n*) b")[1].newline_before);
    assert!(tokens("a\nb")[1].newline_before);
    assert!(tokens("a\r\nb")[1].newline_before);
    assert!(tokens("a\t\n  b")[1].newline_before);

    // A line continuation between tokens is invisible.
    let t = tokens("a \\\n b");
    assert_eq!(t.len(), 2);
    assert!(t[1].space_before && !t[1].newline_before);

    // x_h and x_ h differ.
    assert!(tokens("x_ h")[1].space_before);
}

#[test]
fn incomplete_input() {
    for (src, what) in [
        ("(* open", Unclosed::Comment),
        ("a (* (* *)", Unclosed::Comment),
        ("(*)", Unclosed::Comment),
        ("a \\\n", Unclosed::LineContinuation),
        ("a \\", Unclosed::LineContinuation),
        ("ab\\\n", Unclosed::LineContinuation),
    ] {
        let e = error(src);
        assert_eq!(e.kind(), &ErrorKind::Incomplete(what), "{src:?}");
        assert!(e.is_incomplete());
    }
    assert!(!error("a`").is_incomplete());
}

#[test]
fn byte_order_mark() {
    let t = tokens("\u{FEFF}x");
    assert_eq!(t[0].kind, sym("x"));
    assert_eq!(t[0].span, Span::new(3, 4));
}

// --- Patterns, slots, Out ----------------------------------------------------

#[test]
fn blanks() {
    use BlankKind::*;
    assert_eq!(kinds("_"), [blank(None, Blank, None, false)]);
    assert_eq!(kinds("__"), [blank(None, Sequence, None, false)]);
    assert_eq!(kinds("___"), [blank(None, NullSequence, None, false)]);
    assert_eq!(kinds("x_"), [blank(Some("x"), Blank, None, false)]);
    assert_eq!(kinds("_h"), [blank(None, Blank, Some("h"), false)]);
    assert_eq!(
        kinds("x__h"),
        [blank(Some("x"), Sequence, Some("h"), false)]
    );
    assert_eq!(
        kinds("x___h"),
        [blank(Some("x"), NullSequence, Some("h"), false)]
    );
    assert_eq!(
        kinds("x_a`b"),
        [blank(Some("x"), Blank, Some("a`b"), false)]
    );
    assert_eq!(kinds("x_."), [blank(Some("x"), Blank, None, true)]);
    assert_eq!(kinds("_."), [blank(None, Blank, None, true)]);
    // All Mathematica.
    assert_eq!(
        kinds("x_ h"),
        [blank(Some("x"), Blank, None, false), sym("h")]
    );
    assert_eq!(
        kinds("____"),
        [
            blank(None, NullSequence, None, false),
            blank(None, Blank, None, false)
        ]
    );
    assert_eq!(
        kinds("x_h_"),
        [
            blank(Some("x"), Blank, Some("h"), false),
            blank(None, Blank, None, false)
        ]
    );
    assert_eq!(kinds("_.x"), [blank(None, Blank, None, true), sym("x")]);
    assert_eq!(
        kinds("x_.5"),
        [blank(Some("x"), Blank, None, true), num("5")]
    );
    assert_eq!(
        kinds("_..."),
        [blank(None, Blank, None, true), op(Op::DotDot)]
    );
    assert_eq!(kinds("_.."), [blank(None, Blank, None, true), op(Op::Dot)]); // an error in the parser
    // Mathematica: `__.` is an error; only one underscore takes the dot.
    assert_eq!(
        kinds("x__."),
        [blank(Some("x"), Sequence, None, false), op(Op::Dot)]
    );
}

#[test]
fn slots_and_out() {
    use TokenKind::{Out, Slot, SlotSequence};
    // All Mathematica.
    assert_eq!(kinds("#"), [Slot(SlotArg::Index(int(1)))]);
    assert_eq!(kinds("#0"), [Slot(SlotArg::Index(int(0)))]);
    assert_eq!(kinds("#3"), [Slot(SlotArg::Index(int(3)))]);
    assert_eq!(kinds("# 3"), [Slot(SlotArg::Index(int(1))), num("3")]);
    assert_eq!(kinds("#1a"), [Slot(SlotArg::Index(int(1))), sym("a")]);
    assert_eq!(kinds("#name"), [Slot(SlotArg::Name("name".into()))]);
    assert_eq!(kinds("#a1"), [Slot(SlotArg::Name("a1".into()))]);
    assert_eq!(kinds("#a`b"), [Slot(SlotArg::Name("a`b".into()))]);
    assert_eq!(kinds(r#"#"x y""#), [Slot(SlotArg::Name("x y".into()))]);
    assert_eq!(kinds("##"), [SlotSequence(int(1))]);
    assert_eq!(kinds("##2"), [SlotSequence(int(2))]);
    assert_eq!(kinds("%"), [Out(OutArg::Last)]);
    assert_eq!(kinds("%%"), [Out(OutArg::Back(2))]);
    assert_eq!(kinds("%%%"), [Out(OutArg::Back(3))]);
    assert_eq!(kinds("%3"), [Out(OutArg::Line(int(3)))]);
    assert_eq!(kinds("%%3"), [Out(OutArg::Back(2)), num("3")]);
}

// --- Operators ---------------------------------------------------------------

#[test]
fn every_operator_reads_back() {
    for &o in Op::ALL {
        assert_eq!(kinds(o.as_str()), [op(o)], "{}", o.as_str());
    }
    let mut spellings: Vec<_> = Op::ALL.iter().map(|o| o.as_str()).collect();
    spellings.sort_unstable();
    spellings.dedup();
    assert_eq!(spellings.len(), Op::ALL.len());
}

#[test]
fn unicode_operators() {
    for (src, o) in [
        ("→", Op::Rule),
        ("\u{F522}", Op::Rule),
        ("⧴", Op::RuleDelayed),
        ("\u{F51F}", Op::RuleDelayed),
        ("∈", Op::Element),
        ("∂", Op::PartialD),
    ] {
        assert_eq!(kinds(src), [op(o)], "{src}");
    }
    // Mathematica: a\[Rule]b is Rule[a, b].
    assert_eq!(kinds(r"a\[Rule]b"), [sym("a"), op(Op::Rule), sym("b")]);
}

#[test]
fn longest_match() {
    use Op::*;
    let cases: &[(&str, &[Op])] = &[
        ("a->b", &[MinusGreater]),
        ("a-->b", &[MinusMinus, Greater]),
        ("a<->b", &[LessMinusGreater]),
        ("a<-b", &[Less, Minus]),
        ("x|->y", &[BarMinusGreater]),
        ("a||b", &[BarBar]),
        ("f@@@x", &[AtAtAt]),
        ("a;;b", &[SemiSemi]),
        ("a===b", &[EqualEqualEqual]),
        ("a=!=b", &[EqualBangEqual]),
        ("a!=b", &[BangEqual]),
        ("x^:=y", &[CaretColonEqual]),
        ("x//=f", &[SlashSlashEqual]),
        ("f//@x", &[SlashSlashAt]),
        ("a>>>b", &[GreaterGreaterGreater]),
        ("a...b", &[DotDotDot]),
        ("a::b", &[ColonColon]),
    ];
    for &(src, expected) in cases {
        let ops: Vec<_> = kinds(src)
            .into_iter()
            .filter_map(|k| match k {
                TokenKind::Op(o) => Some(o),
                _ => None,
            })
            .collect();
        assert_eq!(ops, expected, "{src}");
    }
    assert_eq!(
        kinds("f[[1]]"),
        [sym("f"), op(LPart), num("1"), op(RBracket), op(RBracket)]
    );
}

// --- Spans -------------------------------------------------------------------

#[test]
fn spans() {
    let spans = |src| {
        tokens(src)
            .iter()
            .map(|t| (t.span.start, t.span.end))
            .collect::<Vec<_>>()
    };
    assert_eq!(spans("ab + 1.5"), [(0, 2), (3, 4), (5, 8)]);
    assert_eq!(spans("αβ+x"), [(0, 4), (4, 5), (5, 6)]);
    assert_eq!(spans(r"\[Alpha] x"), [(0, 8), (9, 10)]);
    assert_eq!(spans(r#""a\nb" x_h"#), [(0, 6), (7, 10)]);
    let mut lexer = Lexer::new("x ");
    lexer.next_token().unwrap();
    assert_eq!(lexer.next_token().unwrap().span, Span::new(2, 2));
    assert_eq!(lexer.next_token().unwrap().kind, TokenKind::Eof);
}

#[test]
fn line_and_column() {
    let src = "a\nbc\r\nαx";
    assert_eq!(Span::new(0, 1).line_col(src), (1, 1));
    assert_eq!(Span::new(3, 4).line_col(src), (2, 2));
    assert_eq!(Span::new(6, 8).line_col(src), (3, 1));
    assert_eq!(Span::new(8, 9).line_col(src), (3, 2)); // after the two-byte α
    assert_eq!(Span::new(1, 4).to(Span::new(6, 8)), Span::new(1, 8));
}

// --- Properties ----------------------------------------------------------------

/// Lexes `src` to the end or the first error, checking that spans move
/// forward, stay on character boundaries and borrow the right text.
fn check_tokens(src: &str) -> Result<(), TestCaseError> {
    let mut lexer = Lexer::new(src);
    let mut last_end = 0;
    for _ in 0..=src.len() {
        let Ok(token) = lexer.next_token() else {
            return Ok(());
        };
        let span = token.span;
        prop_assert!(last_end <= span.start && span.start <= span.end && span.end <= src.len());
        prop_assert!(src.is_char_boundary(span.start) && src.is_char_boundary(span.end));
        if let TokenKind::Symbol(Cow::Borrowed(name)) = &token.kind
            && !name.starts_with("System`")
        {
            prop_assert_eq!(*name, &src[span.start..span.end]);
        }
        if token.kind == TokenKind::Eof {
            prop_assert_eq!(span.start, src.len());
            return Ok(());
        }
        prop_assert!(!span.is_empty());
        last_end = span.end;
    }
    prop_assert!(false, "the lexer did not reach the end");
    Ok(())
}

/// A number literal in base `radix`, as `rtm-num` reads it.
fn literal() -> impl Strategy<Value = String> {
    let radix = prop_oneof![Just(10u32), 2u32..=36];
    radix.prop_flat_map(|radix| {
        let digit = (0..radix).prop_map(move |d| char::from_digit(d, radix).unwrap());
        let digits = |n| proptest::collection::vec(digit.clone(), n).prop_map(String::from_iter);
        (
            digits(1..20),
            proptest::option::of(digits(0..20)),
            proptest::option::of(proptest::option::of(1u32..60)),
            proptest::option::of(-40i32..40),
        )
            .prop_map(move |(int, frac, precision, exponent)| {
                let mut s = if radix == 10 {
                    String::new()
                } else {
                    format!("{radix}^^")
                };
                s += &int;
                if let Some(frac) = frac {
                    s.push('.');
                    s += &frac;
                }
                if let Some(precision) = precision {
                    s.push('`');
                    if let Some(p) = precision {
                        s += &p.to_string();
                    }
                }
                if let Some(e) = exponent {
                    s += &format!("*^{e}");
                }
                s
            })
    })
}

proptest! {
    #[test]
    fn never_panics_on_any_text(src in any::<String>()) {
        check_tokens(&src)?;
    }

    #[test]
    fn never_panics_on_syntax_soup(
        src in r#"[a-z0-9 .`^*_#%"\\\[\]():;=!+\-<>|&@~?'{},/\n\rαπ∞→]{0,40}"#
    ) {
        check_tokens(&src)?;
    }

    #[test]
    fn number_literals_match_rtm_num(text in literal()) {
        let mut lexer = Lexer::new(&text);
        match (text.parse::<Number>(), lexer.next_token()) {
            (Ok(n), Ok(token)) => {
                prop_assert_eq!(token.kind, TokenKind::Number(n));
                prop_assert_eq!(token.span, Span::new(0, text.len()));
                prop_assert_eq!(lexer.next_token().unwrap().kind, TokenKind::Eof);
            }
            (Err(e), Err(lexed)) => {
                prop_assert_eq!(lexed.kind(), &ErrorKind::InvalidNumber(e));
            }
            (expected, got) => prop_assert!(false, "{text}: {expected:?} vs {got:?}"),
        }
    }
}
