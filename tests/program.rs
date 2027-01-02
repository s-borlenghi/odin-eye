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
    assert!(error.contains("not a program for Windows or Linux"));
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

/// Only a header and one part with a single `ret`.
#[test]
fn reads_programs_for_linux() {
    let mut bytes = vec![0; 0x100];
    let mut put = |position: usize, more: &[u8]| {
        bytes[position..position + more.len()].copy_from_slice(more);
    };
    put(0, b"\x7FELF\x02\x01\x01");
    put(16, &[2, 0, 62, 0, 1]);
    put(24, &0x40_0080_u64.to_le_bytes());
    put(32, &[64]);
    put(52, &[64, 0, 56, 0, 1]);
    put(64, &[1, 0, 0, 0, 5]);
    for (place, number) in [0, 0x40_0000, 0x40_0000, 0x100, 0x100, 0x1000_u64]
        .iter()
        .enumerate()
    {
        put(72 + place * 8, &number.to_le_bytes());
    }
    put(0x80, &[0xC3]);
    let path = std::env::temp_dir().join(format!("odin-eye-test-{}", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let path_text = path.to_str().unwrap();
    let all = run(&["--header", "--sections", path_text]);
    let quick = run(&["--sections", path_text]);
    std::fs::remove_file(&path).unwrap();

    let all = String::from_utf8(all.stdout).unwrap();
    assert!(all.contains("System         Linux"), "{all}");
    assert!(all.contains("Start address  0x400080"), "{all}");
    let quick = String::from_utf8(quick.stdout).unwrap();
    assert!(quick.contains("load1"), "{quick}");
    assert!(all.ends_with(&quick), "{all}");
}
