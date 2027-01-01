# State

At most one page. `/check` keeps it up to date.

## Now
Goal: publish the app for Windows, macOS and Linux.

| Step | Who | State |
|---|---|---|
| QA of `feature/triage` | engineer | open |
| Look at the app on a real Mac and on Linux | engineer | open |
| Read the translations: Italian by the engineer, the others by people who speak them | engineer | open |
| Read and understand the code: `src/pe/`, then `src/analysis/code.rs` | engineer | open |

## Checked on 2027-01-01
- Libraries that are loaded later: for 285 of 286 Windows files the same as Microsoft's `dumpbin`. The other one is a 16-bit file, which is refused.
- The signer: the same as Windows says for all 268 files with a signature of their own, of 299 that were read.
- The warning about code in other programs: 12 of about 4,400 Windows files have it, before 35. Not tried with malware.
- The warning "The signature does not fit the file": no false alarm in 149 files that Windows calls valid. Of 48 changed copies that Windows refuses, 46 were found. One of the others uses SHA-1, in the other the signature itself was changed.
- The overview with the signature was looked at in the real app on Windows, in English and Italian.
- The JSON of 550 Windows files could be read by another program.
- 61,524 damaged copies, made by `examples/damage.rs`. None crashed the tool.
- 14,298 damaged copies of 802 small Windows files were read completely, with all views. None crashed the tool.
- The graph of an invented function with 800 blocks is drawn. Before, about 600 could empty the window.
- The fixes for lists and translations were tried in the real app, in Italian.
- The page that writes questions for an AI was tried in the real app. An answer of an AI to such a question has not been checked.

## Checked on 2026-12-31
- The exports of 6 Windows libraries were the same as those of Microsoft's `dumpbin`. The imports of 8 files were checked with an earlier version.
- 1,500 files from Windows were analysed completely; none was refused and none crashed the tool.
- The Rust view wrote 3.6 million functions from 3,785 Windows files. Nothing crashed, and the slowest one took 0.1 s.
- 12,500 damaged copies of Windows files were read completely. None crashed the tool.
- The app was driven through all pages with a real file and a file of 383 MB.
- Every page and lesson was opened in all six languages, in a small and a big window. No text is cut off by mistake.

## Ideas, not decided
- Rust view: types, names for values instead of registers, calculations with decimal numbers.
- Compare two files, or two saved memory snapshots (`.dmp`): what changed?
- Recognise functions of known libraries. Open: where the patterns come from, and whether their licence allows it.
- Prove who signed, not only whether the signature belongs to the file.
- ARM code, other formats such as ELF.

## Known problems
- Rust view: the simplifying is tested with much random 64-bit code. For 32-bit code only single examples are tested. The translation of single instructions is tested with examples too.
- 32-bit programs: functions that are only reached in unusual ways are missing.
