# State

At most one page. `/check` keeps it up to date.

## Now
Goal: publish the app for Windows, macOS and Linux.

| Step | Who | State |
|---|---|---|
| Look at the app on a real Mac and on Linux | engineer | open |
| Try the assistant with a real API key | engineer | open |
| Read the translations: Italian by the engineer, the others by people who speak them | engineer | open |
| Read and understand the code: `src/pe/`, then `src/analysis/code.rs` | engineer | open |

## Checked on 2027-01-01
- 14,298 damaged copies of 802 small Windows files were read completely, with all views. None crashed the tool.
- The graph of an invented function with 800 blocks is drawn. Before, about 600 could empty the window.
- The fixes for lists, translations and the assistant were tried in the real app, in Italian.

## Checked on 2026-12-31
- The exports of 6 Windows libraries were the same as those of Microsoft's `dumpbin`. The imports of 8 files were checked with an earlier version.
- 1,500 files from Windows were analysed completely; none was refused and none crashed the tool.
- The Rust view wrote 3.6 million functions from 3,785 Windows files. Nothing crashed, and the slowest one took 0.1 s.
- 12,500 damaged copies of Windows files were read completely. None crashed the tool.
- The app was driven through all pages with a real file and a file of 383 MB.
- Every page and lesson was opened in all six languages, in a small and a big window. No text is cut off by mistake.
- The assistant was tried with a wrong key only. A real answer has not been seen yet.

## Ideas, not decided
- Rust view: types, names for values instead of registers, calculations with decimal numbers.
- Compare two files, or two saved memory snapshots (`.dmp`): what changed?
- Look for all signs that a function belongs to a known library.
- JSON output, delay-loaded functions, ARM code, the file's signature, other formats such as ELF.

## Known problems
- Rust view: the simplifying is tested with much random 64-bit code. For 32-bit code only single examples are tested. The translation of single instructions is tested with examples too.
- 32-bit programs: functions that are only reached in unusual ways are missing.
