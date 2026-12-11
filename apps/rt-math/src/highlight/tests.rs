use proptest::prelude::*;

use super::*;

/// The pieces of `src` that are not plain, as (text, class).
fn colored(src: &str, cursor: usize) -> Vec<(&str, Class)> {
    classify(src, cursor, &Contexts::default())
        .into_iter()
        .filter(|(_, class)| *class != Class::Plain)
        .map(|(range, class)| (&src[range], class))
        .collect()
}

/// The pieces with this class.
fn with(src: &str, cursor: usize, wanted: Class) -> Vec<&str> {
    colored(src, cursor)
        .into_iter()
        .filter(|(_, class)| *class == wanted)
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn tokens_get_their_classes() {
    use Class::*;
    let src = "f[x_] := x^2 + \"s\" (* c *) 3.5`10 #2 ##";
    assert_eq!(
        colored(src, usize::MAX),
        [
            ("f", Symbol),
            ("[", Bracket),
            ("x_", Pattern),
            ("]", Bracket),
            ("x", Symbol),
            ("2", Number),
            ("\"s\"", String),
            ("(* c *)", Comment),
            ("3.5`10", Number),
            ("#2", Pattern),
            ("##", Pattern),
        ]
    );
}

#[test]
fn system_symbols_are_told_apart_without_creating_any() {
    let src = "Plus[HighlightTestUnknown, System`HighlightTestFull, Global`Plus, `Plus]";
    assert_eq!(
        with(src, usize::MAX, Class::System),
        ["Plus", "System`HighlightTestFull"]
    );
    assert_eq!(
        with(src, usize::MAX, Class::Symbol),
        ["HighlightTestUnknown", "Global`Plus", "`Plus"]
    );
    // Reading a name for its color does not create the symbol.
    assert!(SymbolId::lookup("Global`HighlightTestUnknown").is_none());
}

#[test]
fn comments_nest_and_patterns_keep_their_parts() {
    assert_eq!(
        colored("(* a (* b *) c *) x__h:0", usize::MAX),
        [
            ("(* a (* b *) c *)", Class::Comment),
            ("x__h", Class::Pattern),
            ("0", Class::Number),
        ]
    );
}

#[test]
fn unclosed_strings_and_comments_run_to_the_end() {
    assert_eq!(
        colored("a + \"abc\n def", usize::MAX)[1..],
        [("\"abc\n def", Class::String)]
    );
    assert_eq!(
        colored("a (* abc", usize::MAX)[1..],
        [("(* abc", Class::Comment)]
    );
}

#[test]
fn reading_goes_on_after_an_error() {
    assert_eq!(
        colored("a € b", usize::MAX),
        [
            ("a", Class::Symbol),
            ("€", Class::Error),
            ("b", Class::Symbol)
        ]
    );
    // Inside a string, up to its closing quote.
    assert_eq!(
        colored("\"x\\qy\" + b", usize::MAX),
        [
            ("\"x", Class::String),
            ("\\q", Class::Error),
            ("y\"", Class::String),
            ("b", Class::Symbol),
        ]
    );
    // An escaped quote does not close the string.
    assert_eq!(
        colored("\"\\q\\\"y\" + b", usize::MAX),
        [
            ("\"", Class::String),
            ("\\q", Class::Error),
            ("\\\"y\"", Class::String),
            ("b", Class::Symbol),
        ]
    );
    assert_eq!(
        colored("\\[Foo] b", usize::MAX),
        [("\\[Foo]", Class::Error), ("b", Class::Symbol)]
    );
}

#[test]
fn brackets_that_close_nothing_or_the_wrong_thing_are_errors() {
    assert_eq!(with("f[x]]", usize::MAX, Class::Error), ["]"]);
    assert_eq!(with("{a)}", usize::MAX, Class::Error), [")"]);
    assert_eq!(with(")", usize::MAX, Class::Error), [")"]);
    // Still open is not an error: more may come.
    assert!(with("f[{(x", usize::MAX, Class::Error).is_empty());
}

#[test]
fn the_bracket_at_the_cursor_shows_its_partner() {
    let src = "f[{a}, b]";
    // On `[`, just after `]`, on `{`.
    assert_eq!(with(src, 1, Class::Match), ["[", "]"]);
    assert_eq!(with(src, 9, Class::Match), ["[", "]"]);
    assert_eq!(with(src, 2, Class::Match), ["{", "}"]);
    // Between `{` and `a` the bracket just after the cursor would be `a`'s;
    // there is none, so the one just before counts.
    assert_eq!(with(src, 3, Class::Match), ["{", "}"]);
    // In the middle of `a`: nothing.
    assert!(with("f[abc]", 4, Class::Match).is_empty());
    // An unclosed bracket has no partner to show.
    assert!(with("f[x", 1, Class::Match).is_empty());
}

#[test]
fn association_brackets_pair_too() {
    assert_eq!(with("<|a -> 1|>", 0, Class::Match), ["<|", "|>"]);
    assert!(with("<|a|>", usize::MAX, Class::Error).is_empty());
}

#[test]
fn part_brackets_pair_with_two_closers() {
    let src = "a[[f[1]]]";
    assert_eq!(with(src, 1, Class::Match), ["[[", "]", "]"]);
    assert_eq!(with(src, 2, Class::Match), ["[[", "]", "]"]);
    assert_eq!(with(src, 4, Class::Match), ["[", "]"]);
    assert_eq!(with(src, 9, Class::Match), ["[[", "]", "]"]);
    assert!(with(src, usize::MAX, Class::Error).is_empty());
}

#[test]
fn bom_and_line_continuations_are_plain() {
    let src = "\u{FEFF}a \\\n+ b";
    assert_eq!(
        colored(src, usize::MAX),
        [("a", Class::Symbol), ("b", Class::Symbol)]
    );
}

proptest! {
    /// On any text, with the cursor anywhere, the pieces cover the text
    /// in order, without gaps, overlaps or empty pieces, and never split a
    /// character.
    #[test]
    fn pieces_tile_any_text(
        src in "[a-z0-9 \"\\\\()\\[\\]{}*#_.`€\n<|>;:=+-]{0,40}|\\PC{0,20}",
        cursor in 0usize..60,
    ) {
        let cursor = (0..=cursor.min(src.len())).rev().find(|&i| src.is_char_boundary(i)).unwrap();
        let pieces = classify(&src, cursor, &Contexts::default());
        let mut end = 0;
        for (range, _) in &pieces {
            prop_assert_eq!(range.start, end);
            prop_assert!(range.end > range.start);
            prop_assert!(src.is_char_boundary(range.start) && src.is_char_boundary(range.end));
            end = range.end;
        }
        prop_assert_eq!(end, src.len());
    }
}
