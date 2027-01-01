# State

At most one page. `/check` keeps it up to date.

## Now
Goal: publish the app for Windows, macOS and Linux.

| Step | Who | State |
|---|---|---|
| QA of `feature/find-main`: overview, Rust view, help beside the code | engineer | open |
| Merge `feature/find-main` and publish it | engineer | open |
| Look at the app on a real Mac and on Linux | engineer | open |
| Read the translations: Italian by the engineer, the others by people who speak them | engineer | open |
| Read and understand the code: `src/pe/`, then `src/analysis/code.rs` | engineer | open |

## Checked on 2027-01-01
- The help for a line of Rust has an answer for each of 27,908 different lines from three Windows programs. It was tried in the real app in English and German.
- 200,000 random programs were run before and after simplifying. 18 did not do the same: 17 of 80,000 for 64-bit, 1 of 120,000 for 32-bit. Those that were looked at all change an address by an unknown amount until it meets another variable.
- Functions found in a sample of 32-bit Windows files: 138,876, before 62,930. Nearly all false ones, such as texts, are gone.
- The Rust view knows where the stack is at the end of about 89% of the 32-bit functions in a sample, before 39%.
- 43,382 more damaged copies did not crash the tool.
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

## Checked on 2026-12-31
- The exports of 6 Windows libraries were the same as those of Microsoft's `dumpbin`. The imports of 8 files were checked with an earlier version.
- 1,500 files from Windows were analysed completely; none was refused and none crashed the tool.
- The Rust view wrote 3.6 million functions from 3,785 Windows files. Nothing crashed, and the slowest one took 0.1 s.
- 12,500 damaged copies of Windows files were read completely. None crashed the tool.
- The app was driven through all pages with a real file and a file of 383 MB.
- Every page was opened in all six languages, in a small and a big window. No text is cut off by mistake.

## Ideas, not decided
- Rust view: types, better names for values instead of registers, calculations with decimal numbers.
- Compare two files, or two saved memory snapshots (`.dmp`): what changed?
- Recognise functions of known libraries. Open: where the patterns come from, and whether their licence allows it.
- Prove who signed, not only whether the signature belongs to the file.
- ARM code, other formats such as ELF.

## Known problems
- Rust view: about 3% of the lines are still machine code, mostly calculations with decimal numbers.
- Rust view: arguments of calls to functions of the program itself are guesses. In 32-bit programs, those in registers are missing.
- Rust view: a saved register is hidden. If an address that was changed by an unknown amount leads to its place, a line is missing.
- 32-bit programs: functions that are only reached in unusual ways can be missing.
- Not tried: packed programs and programs made with MinGW.
