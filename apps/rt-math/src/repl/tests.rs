use super::*;

const LOOK: Look = Look {
    colors: false,
    width: 40,
};

/// What `show` prints, each line cut before its grey label (the times
/// vary), and the exit code.
fn shown(session: &mut Session, src: &str) -> (Vec<String>, Option<u8>) {
    let mut out = Vec::new();
    let code = show(session, src, &LOOK, &mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    let lines = text
        .lines()
        .map(|line| match line.find("   ") {
            Some(gap) if line.contains("->") => {
                let label = line[gap..].trim_start();
                let label = label.rsplit_once(" · ").map_or("", |(label, _)| label);
                format!("{} [{label}]", &line[..gap])
            }
            _ => line.to_owned(),
        })
        .collect();
    (lines, code)
}

#[test]
fn one_statement_shows_no_number() {
    let mut s = Session::new();
    assert_eq!(
        shown(&mut s, "a + b"),
        (vec!["-> a + b []".into(), String::new()], None)
    );
    assert_eq!(
        shown(&mut s, "a // FullForm"),
        (vec!["-> a [FullForm]".into(), String::new()], None)
    );
}

#[test]
fn several_statements_show_their_numbers() {
    let mut s = Session::new();
    assert_eq!(
        shown(&mut s, "a\nb (* end *)\n").0,
        ["-> a [Out[1]]", "-> b [Out[2]]", ""]
    );
}

#[test]
fn warnings_come_before_their_result() {
    let mut s = Session::new();
    assert_eq!(
        shown(&mut s, "f[a,]").0,
        [
            "   Syntax::com: an argument is left out and reads as `Null`",
            "   f[a,]",
            "       ^",
            "-> f[a, Null] []",
            "",
        ]
    );
}

#[test]
fn an_error_takes_the_place_of_a_result() {
    let mut s = Session::new();
    assert_eq!(
        shown(&mut s, "a\nf[x]]").0,
        [
            "-> a [Out[1]]",
            "-> Syntax::sntx: expected the end of the statement, found `]`",
            "   f[x]]",
            "       ^",
            "",
        ]
    );
    assert_eq!(s.line(), 2);
}

#[test]
fn quit_ends_without_the_blank_line() {
    let mut s = Session::new();
    assert_eq!(
        shown(&mut s, "a\nQuit[4]\nb"),
        (vec!["-> a [Out[1]]".into()], Some(4))
    );
}

#[test]
fn nothing_for_an_empty_input() {
    let mut s = Session::new();
    assert_eq!(shown(&mut s, "  (* c *) "), (vec![], None));
}

#[test]
fn validator_asks_for_more_only_while_incomplete() {
    let v = InputValidator {
        contexts: Contexts::default(),
    };
    assert!(matches!(v.validate("f[x,"), ValidationResult::Incomplete));
    assert!(matches!(v.validate("f[x]]"), ValidationResult::Complete));
    assert!(matches!(v.validate("f[x]"), ValidationResult::Complete));
}

#[test]
fn prompt_shows_the_number_on_the_right() {
    let p = InputPrompt { line: 12 };
    assert_eq!(p.render_prompt_left(), "<- ");
    assert_eq!(p.render_prompt_right(), "In[12]");
    assert_eq!(p.render_prompt_multiline_indicator(), "   ");
}
