use super::*;

fn args(list: &[&str]) -> Result<Command, CliError> {
    parse(list.iter().map(OsString::from))
}

fn file(name: &str) -> Result<Command, CliError> {
    Ok(Command::Run(Input::File(PathBuf::from(name))))
}

#[test]
fn input_comes_from_stdin_or_one_file() {
    assert_eq!(args(&[]), Ok(Command::Run(Input::Stdin)));
    assert_eq!(args(&["-"]), Ok(Command::Run(Input::Stdin)));
    assert_eq!(args(&["a.rtm"]), file("a.rtm"));
    assert_eq!(args(&["a.rtm", "b.rtm"]), Err(CliError::TooManyFiles));
    assert_eq!(args(&["-", "b.rtm"]), Err(CliError::TooManyFiles));
}

#[test]
fn double_dash_ends_options() {
    assert_eq!(args(&["--", "-h"]), file("-h"));
    assert_eq!(args(&["--", "-"]), file("-"));
    assert_eq!(args(&["a.rtm", "--"]), file("a.rtm"));
    assert_eq!(args(&["-", "--"]), Ok(Command::Run(Input::Stdin)));
    assert_eq!(args(&["--", "--"]), file("--"));
}

#[test]
fn help_and_version_win() {
    for list in [
        &["-h"][..],
        &["--help"],
        &["a.rtm", "--help"],
        &["--help", "--bad"],
    ] {
        assert_eq!(args(list), Ok(Command::Help), "{list:?}");
    }
    assert_eq!(args(&["-V"]), Ok(Command::Version));
    assert_eq!(args(&["--version", "a", "b"]), Ok(Command::Version));
}

#[test]
fn unknown_options() {
    assert_eq!(
        args(&["--bad"]),
        Err(CliError::UnknownOption("--bad".into()))
    );
    assert_eq!(args(&["-x"]), Err(CliError::UnknownOption("-x".into())));
    assert_eq!(
        CliError::UnknownOption("-x".into()).to_string(),
        "unknown option '-x'"
    );
}

#[cfg(unix)]
#[test]
fn file_names_need_not_be_utf8() {
    use std::os::unix::ffi::OsStringExt;
    let name = OsString::from_vec(vec![b'-', 0xff]);
    assert_eq!(
        parse([name.clone()]),
        Ok(Command::Run(Input::File(PathBuf::from(name))))
    );
}
