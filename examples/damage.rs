//! Reads damaged copies of all small program files in a folder, and says whether one crashed.
//!
//! The copies are only in memory; no file is changed or run. For people who work on the project:
//!
//! `cargo run --release --example damage -- <folder> [seconds]`

use std::fs;
use std::panic::catch_unwind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

use odin_eye::analysis::{Program, find_signs, list_function, write_rust};
use odin_eye::elf::is_elf;

const BIGGEST_FILE: usize = 300_000;
/// Of each copy. The first ones and the last ones are read.
const MOST_FUNCTIONS: usize = 60;

fn main() -> ExitCode {
    let mut words = std::env::args_os().skip(1);
    let Some(folder) = words.next() else {
        eprintln!("Usage: damage <folder> [seconds]");
        return ExitCode::from(2);
    };
    let seconds = words.next().and_then(|word| word.to_str()?.parse().ok());
    let end = Instant::now() + Duration::from_secs(seconds.unwrap_or(40));
    let files = match small_programs(Path::new(&folder)) {
        Ok(files) if !files.is_empty() => files,
        Ok(_) => {
            eprintln!("There is no small program in this folder.");
            return ExitCode::from(1);
        }
        Err(error) => {
            eprintln!("The folder cannot be read: {error}");
            return ExitCode::from(1);
        }
    };

    let (next, readable, crashed) = <(AtomicUsize, AtomicUsize, AtomicUsize)>::default();
    // Half of the processors, so that the computer stays usable.
    let workers = thread::available_parallelism().map_or(1, |count| count.get().div_ceil(2));
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while Instant::now() < end {
                    let number = next.fetch_add(1, Relaxed);
                    let (path, good) = &files[number % files.len()];
                    let bytes = damage(good, number as u64);
                    match catch_unwind(|| read_everything(bytes)) {
                        Ok(was_read) => readable.fetch_add(was_read.into(), Relaxed),
                        Err(_) => {
                            println!("Crash: copy {number} of {}", path.display());
                            crashed.fetch_add(1, Relaxed)
                        }
                    };
                }
            });
        }
    });

    let crashed = crashed.into_inner();
    println!(
        "{} copies of {} files, {} of them readable, {crashed} crashes",
        next.into_inner(),
        files.len(),
        readable.into_inner()
    );
    ExitCode::from(u8::from(crashed > 0))
}

/// Sorted, so that the same number always means the same copy.
fn small_programs(folder: &Path) -> std::io::Result<Vec<(PathBuf, Vec<u8>)>> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= BIGGEST_FILE as u64)
        })
        .collect();
    paths.sort();
    let files = paths.into_iter().filter_map(|path| {
        let bytes = fs::read(&path).ok()?;
        (bytes.starts_with(b"MZ") || is_elf(&bytes)).then_some((path, bytes))
    });
    Ok(files.collect())
}

/// Changes some bytes, half of them in the header, or cuts the end off.
fn damage(good: &[u8], number: u64) -> Vec<u8> {
    let mut state = number;
    // SplitMix64: simple invented numbers, the same in each run.
    let mut below = |most: usize| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (state ^ state >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((mixed ^ mixed >> 31) % most.max(1) as u64) as usize
    };
    let mut bytes = good.to_vec();
    if below(8) == 0 {
        bytes.truncate(below(good.len()));
    }
    for _ in 0..=below(12) {
        let area = if below(2) == 0 { 0x400 } else { usize::MAX };
        let place = below(bytes.len().min(area));
        let values = [0, 1, 0x7F, 0x80, 0xFF, below(256) as u8];
        let value = values[below(values.len())];
        if let Some(byte) = bytes.get_mut(place) {
            *byte = value;
        }
    }
    bytes
}

/// Makes all views. `false` if the file was refused, which is fine.
fn read_everything(bytes: Vec<u8>) -> bool {
    let Ok(program) = Program::read(bytes) else {
        return false;
    };
    let _ = find_signs(&program);
    for text in &program.texts {
        let _ = text.read(&program.bytes, 100);
    }
    let functions = &program.code.functions;
    let half = MOST_FUNCTIONS / 2;
    for &function in functions
        .iter()
        .take(half)
        .chain(functions.iter().rev().take(half))
    {
        let _ = list_function(&program, function);
        let _ = write_rust(&program, function);
        let _ = program.name_of(function.start);
    }
    true
}
