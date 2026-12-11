// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `rtm` binary in plain mode: piped input and files.

use std::io::Write;
use std::process::{Command, Stdio};

struct Run {
    code: i32,
    out: String,
    err: String,
}

fn rtm(args: &[&str], stdin: &str) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rtm"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("rtm starts");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    Run {
        code: output.status.code().expect("rtm exits normally"),
        out: String::from_utf8(output.stdout).unwrap(),
        err: String::from_utf8(output.stderr).unwrap(),
    }
}

#[test]
fn one_line_per_statement() {
    let run = rtm(
        &[],
        "a - 2b\nf[x_] := x^2 + 1\n(a + b) + c // FullForm\nx^2/y // TeXForm\nx = 5;\n",
    );
    assert_eq!(
        run.out,
        "a - 2*b\nf[x_] := x^2 + 1\nPlus[Plus[a, b], c]\n\\frac{x^2}{y}\nx = 5;\n"
    );
    assert_eq!(run.err, "");
    assert_eq!(run.code, 0);
}

#[test]
fn warnings_go_to_stderr_with_the_line() {
    let run = rtm(&[], "a\nf[a,]\n");
    assert_eq!(run.out, "a\nf[a, Null]\n");
    assert_eq!(
        run.err,
        "<stdin>:2:5: warning: Syntax::com: an argument is left out and reads as `Null`\n  \
         f[a,]\n      ^\n"
    );
    assert_eq!(run.code, 0);
}

#[test]
fn error_stops_reading_with_exit_code_1() {
    let run = rtm(&[], "a\nf[x]]\nb\n");
    assert_eq!(run.out, "a\n");
    assert_eq!(
        run.err,
        "<stdin>:2:5: error: Syntax::sntx: expected the end of the statement, found `]`\n  \
         f[x]]\n      ^\n"
    );
    assert_eq!(run.code, 1);
}

#[test]
fn unfinished_input_is_an_error() {
    let run = rtm(&[], "f[x,\n  y");
    assert_eq!(run.out, "");
    assert!(
        run.err
            .starts_with("<stdin>:1:2: error: Syntax::sntxi: `[` is not closed\n")
    );
    assert_eq!(run.code, 1);
}

#[test]
fn quit_sets_the_exit_code() {
    let run = rtm(&[], "a\nQuit[3]\nb\n");
    assert_eq!(run.out, "a\n");
    assert_eq!(run.code, 3);
    assert_eq!(rtm(&[], "Exit").code, 0);
}

#[test]
fn reads_a_file() {
    let dir = std::env::temp_dir().join(format!("rtm-plain-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("input.rtm");
    std::fs::write(&path, "a + b\n{1,}\n").unwrap();
    let name = path.to_str().unwrap();
    let run = rtm(&[name], "ignored");
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(run.out, "a + b\n{1, Null}\n");
    assert!(
        run.err
            .starts_with(&format!("{name}:2:4: warning: Syntax::com:"))
    );
    assert_eq!(run.code, 0);
}

#[test]
fn bad_command_lines_and_missing_files_exit_with_2() {
    let run = rtm(&["--bad"], "");
    assert_eq!(run.code, 2);
    assert_eq!(
        run.err,
        "rtm: unknown option '--bad'\nTry 'rtm --help' for more information.\n"
    );
    let run = rtm(&["/no/such/file.rtm"], "");
    assert_eq!(run.code, 2);
    assert!(run.err.starts_with("rtm: /no/such/file.rtm: "));
    assert_eq!(rtm(&["a", "b"], "").code, 2);
}

#[test]
fn help_and_version() {
    let run = rtm(&["--version"], "");
    assert_eq!(run.out, format!("RT-Math {}\n", env!("CARGO_PKG_VERSION")));
    let run = rtm(&["-h"], "");
    assert!(run.out.contains("Usage: rtm [OPTIONS] [FILE]"));
    assert_eq!(run.code, 0);
}

#[test]
fn input_that_is_not_utf8_exits_with_2() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rtm"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"a\xff").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("rtm: <stdin>: "));
}

#[cfg(unix)]
#[test]
fn warnings_come_before_their_output_on_one_stream() {
    let output = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "printf 'a\\nf[a,]\\nb\\n' | '{}' 2>&1",
            env!("CARGO_BIN_EXE_rtm")
        ))
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines[0], "a");
    assert!(lines[1].starts_with("<stdin>:2:5: warning: Syntax::com:"));
    assert_eq!(lines[4..], ["f[a, Null]", "b"]);
}
