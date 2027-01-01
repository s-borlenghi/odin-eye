//! Runs the finished program. On Windows its own .exe is a real program file to test with.

use std::process::{Command, Output};

const PROGRAM: &str = env!("CARGO_BIN_EXE_odin-eye");

fn run(words: &[&str]) -> Output {
    Command::new(PROGRAM).args(words).output().unwrap()
}

#[test]
#[cfg(windows)]
fn reads_itself() {
    let output = run(&[PROGRAM]);
    let text = String::from_utf8(output.stdout).unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(text.contains(".text"));
    assert!(text.to_lowercase().contains("kernel32.dll"));
}

#[test]
#[cfg(windows)]
fn compares_itself() {
    let output = run(&["--compare", PROGRAM, PROGRAM]);
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(text.contains(" the same, 0 changed, 0 new, 0 gone"));
    assert!(!text.contains("Texts"));

    let output = run(&["--compare", PROGRAM, "Cargo.toml"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("Cargo.toml: ")
    );
}

#[test]
fn reports_a_file_that_is_no_program() {
    let output = run(&["Cargo.toml"]);
    let error = String::from_utf8(output.stderr).unwrap();

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(error.contains("not a program file"));
}

#[test]
fn reports_wrong_options() {
    assert_eq!(run(&[]).status.code(), Some(2));
    assert_eq!(run(&["--what"]).status.code(), Some(2));
}

#[test]
fn shows_help() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8(output.stdout).unwrap().contains("Usage:"));
}
