# State

At most one page. `/check` keeps it up to date.

## Now
Goal: publish version 0.1.0 with the desktop app.

| Step | Who | State |
|---|---|---|
| Library, command line tool and desktop app | Claude, when asked | done |
| Rust view without AI, and the guide | Claude, when asked | done |
| Try the app with your own files | engineer | next |
| Read and understand the code: `src/pe/`, then `src/analysis/code.rs` | engineer | open |
| Merge `feature/desktop-app` into `main`, push, and see that both test jobs pass | engineer | open |
| Tag `v0.1.0` and check both programs under "Releases" | engineer | open |

## Checked on 2026-12-31
- The exports of 6 Windows libraries were the same as those of Microsoft's `dumpbin`. The imports of 8 files were checked with an earlier version.
- 1,500 files from Windows were analysed completely; none was refused and none crashed the tool.
- The Rust view wrote 3.6 million functions from 3,785 Windows files. Nothing crashed, and the slowest one took 0.1 s.
- The app was driven through all pages with a real file and a file of 383 MB.
- The assistant was tried with a wrong key only. A real answer has not been seen yet.

## Ideas, not decided
- Rust view: types, names for values instead of registers, calculations with decimal numbers.
- Compare two files, or two saved memory snapshots (`.dmp`): what changed?
- Look for all signs that a function belongs to a known library.
- JSON output, delay-loaded functions, ARM code, the file's signature, other formats such as ELF.
- An installer.

## Known problems
- Rust view: the simplifying is tested with much random 64-bit code. For 32-bit code only single examples are tested. The translation of single instructions is tested with examples too.
- 32-bit programs: functions that are only reached in unusual ways are missing.
- The release workflow has not run yet, and the new test workflow has not either.
