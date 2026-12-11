use super::*;

fn names(prefix: &str) -> Vec<(String, String)> {
    candidates(prefix, &Contexts::default())
}

fn pair(name: &str, context: &str) -> (String, String) {
    (name.to_owned(), context.to_owned())
}

#[test]
fn short_names_of_system_and_user_symbols() {
    SymbolId::intern("Global`completeTestVariable").unwrap();
    assert!(names("Pl").contains(&pair("Plus", "System`")));
    assert!(names("Pl").iter().all(|(name, _)| name.starts_with("Pl")));
    assert_eq!(
        names("completeTestV"),
        [pair("completeTestVariable", "Global`")]
    );
    // Case matters, as in names themselves.
    assert!(names("pl").iter().all(|(name, _)| name.starts_with("pl")));
}

#[test]
fn names_with_a_context_mark_complete_as_written() {
    SymbolId::intern("Global`completeTestRelative").unwrap();
    assert!(names("System`Pl").contains(&pair("System`Plus", "System`")));
    assert_eq!(
        names("`completeTestR"),
        [pair("`completeTestRelative", "Global`")]
    );
    assert_eq!(
        names("Global`completeTestR"),
        [pair("Global`completeTestRelative", "Global`")]
    );
}

#[test]
fn shadowed_and_temporary_symbols_are_not_offered_short() {
    // `Plus` reads as System`Plus, so Global`Plus is only offered in full.
    SymbolId::intern("Global`Plus").unwrap();
    assert_eq!(names("Plus").iter().filter(|(n, _)| n == "Plus").count(), 1);
    assert!(names("Global`Plu").contains(&pair("Global`Plus", "Global`")));
    SymbolId::intern_temporary("Global`completeTestTemp$1").unwrap();
    assert!(names("completeTestTemp").is_empty());
}

#[test]
fn names_come_sorted_once_each() {
    let found = names("P");
    let mut sorted = found.clone();
    sorted.sort();
    assert_eq!(found, sorted);
    assert!(found.len() > 5);
}

#[test]
fn an_empty_word_completes_to_nothing() {
    assert!(names("").is_empty());
}

#[test]
fn the_word_before_the_cursor() {
    for (line, pos, start) in [
        ("f[ab", 4, 2),
        ("ab cd", 2, 0),
        ("2xy", 3, 1),
        ("a`b", 3, 0),
        ("#ab", 3, 1),
        ("x_Int", 5, 2),
        ("αβ", 4, 0),
        ("f[", 2, 2),
    ] {
        assert_eq!(word_start(line, pos), start, "{line:?} at {pos}");
    }
}

fn complete(line: &str, pos: usize) -> Vec<(String, usize, usize)> {
    let mut completer = NameCompleter {
        contexts: Contexts::default(),
    };
    completer
        .complete(line, pos)
        .suggestions()
        .iter()
        .map(|s| (s.value.clone(), s.span.start, s.span.end))
        .collect()
}

#[test]
fn suggestions_replace_the_word() {
    let found = complete("f[Plu", 5);
    assert!(found.contains(&("Plus".to_owned(), 2, 5)));
}

#[test]
fn nothing_inside_strings_and_comments() {
    assert!(complete("\"Plu", 4).is_empty());
    assert!(complete("\"a Plu\"", 6).is_empty());
    assert!(complete("(* Plu", 6).is_empty());
    assert!(complete("(* Plu *)", 6).is_empty());
    // Right after a closed string or comment, names complete again.
    assert!(!complete("\"a\" Plu", 7).is_empty());
    assert!(!complete("(* c *) Plu", 11).is_empty());
}

#[test]
fn inside_text_ends_at_a_closing_quote_or_comment_mark() {
    let ctx = Contexts::default();
    assert!(!inside_text("\"a\"", 3, &ctx));
    assert!(inside_text("\"ab", 3, &ctx));
    assert!(!inside_text("(* c *)", 7, &ctx));
    assert!(inside_text("(* c *", 6, &ctx));
    assert!(!inside_text("\"a\"", 0, &ctx));
}
