# State

At most one page. `/check` keeps it up to date.

## Now
Version 1.7.0 is published for Windows, macOS and Linux. Goal: see that it works for people on all three.

| Step | Who | State |
|---|---|---|
| QA of 1.0.0: overview, guide, Rust view with decimal numbers, help beside the code | engineer | open |
| Look at the app on a real Mac and on Linux | engineer | open |
| Read the translations: Italian by the engineer, the others by people who speak them | engineer | open |
| Read and understand the code: `src/pe/`, then `src/analysis/code.rs` | engineer | open |

## Plan
Each step ends with tests, a hunt for bugs, a merge and a version on GitHub.

| Step | What | State |
|---|---|---|
| 1 | Use 1.0.0 on real programs, a real Mac and a real Linux desktop | open, engineer |
| 2 | Rust view: every difference in random programs is fixed or explained, and unsure places are marked | done |
| 3 | Rust view: each value has its own name, and the user can change it | done |
| 4 | Emulator: calculate one function step by step, with real values, and show why it would crash | done |
| 5 | Recognise functions of known libraries | done |
| 6 | Recognise packed programs, and try the signs with more files | done |
| 7 | Compare two versions of a program. Export and import names and comments | done |
| 8 | Instructions that work on many numbers at once, and old 32-bit decimal ones | done |
| 9 | ARM code, then Linux programs | next |

## Checked on 2027-01-01
- Rust view, old decimal instructions: of 20,000 invented pieces of code, 19,999 gave the same numbers as the processor of this computer. The other one needs a number too small for an `f64`. 224,000 random programs did the same before and after simplifying; 5 differ only in the bits of a number that is none.
- Rust view: lines that are still machine code are 0.14% in a sample of 64-bit Windows files, before 0.76%, and 0.26% in 32-bit ones, before 1.75%. Many of the rest are data that is no code. 3.1 million functions were written, the slowest in 0.2 s. 71,446 damaged copies did not crash the tool. The new lines and their help were tried in the real app in six languages.
- Descriptions of instructions for several numbers were compared with the manual and have fixed tests, but not with a processor.
- Two versions: 2,326 pairs of Windows files, with 2.1 million functions, were compared with the exported names hidden. Of the functions whose name is known in both, 50,606 got the right partner, 271 a wrong one, and 2,085 none. The slowest file took 0.3 s. Comparing, taking over notes, export and import were tried in the real app in six languages and a small window; the two dialogs that choose a file were not.
- Signs: tried with 18,772 honest files of Windows and of installed programs. None got the name of a packer. "Can change its own code" is in 3 of them, before 22; "The code looks packed or encrypted" in 18, before 51. Most of these 18 really hold encrypted code, such as copy protection.
- Known functions: in two own programs with Microsoft's libraries inside, 632 of about 2,200 functions were recognised, all with the name that the linker wrote. In 6,594 Windows files 33,308 were recognised; the 1,390 that are also exported all had the right name.
- Emulator: 558,000 random instructions of 275 kinds gave the same result as the processor of this computer, also the flags, and going back restored everything. This was done for 64-bit; 32-bit code uses the same calculations and has only the fixed tests.
- Emulator: 370,000 functions of Windows files were calculated. Nothing crashed the tool. About 1 of 2,000 (64-bit) and 1 of 200 (32-bit) met an instruction that it does not know.
- Emulator: starting, steps, going back, questions, memory and mistakes in the values were tried in the real app, in six languages and a small window.
- Variables: 1,080,000 random programs did the same before and after simplifying, and no variable was mixed up with another. All functions of the Windows files were written again without a crash, and 38,114 damaged copies too.
- Naming a variable, taking the name back and seeing it everywhere were tried in the real app, also with a name that looks like HTML.
- Going back, choosing lines and copying were tried in the real app with 40 checks, in all three views. The dialog fits into the smallest window in five languages.
- The update from 0.2.0 to 1.0.0 was tried on GitHub's computers: on Windows the old program goes away and the notes stay, on Linux the notes move to the new folder. Not tried on a Mac, where nothing has moved.
- GitHub installs and removes the app on Windows for each release, for everybody and for one user.
- The guide: all 14 lessons were opened in the real app in six languages, in a small and a big window, with their pictures.
- The help for a line of Rust has an answer for each of 83,226 different lines from four programs. It was tried in the real app in English, German and Italian.
- Decimal numbers: 826,499 random pieces of code gave the same results as the processor of this computer, before and after simplifying.
- `main` was found in all 247 Cygwin programs of Git for Windows, and in 50 of 51 made with MinGW. The other one is written in Go.
- 2,380,000 random programs, half 64-bit and half 32-bit, did the same before and after simplifying. Not counted are those that read a hidden saved register through a calculated address (about 7 of 100,000), and 32-bit ones that read a place on the stack which nothing has filled (about 1 of 100,000).
- The note about hidden saved registers is in 0.73% of 769,744 functions of 64-bit Windows files, and in 0.53% of 473,375 of 32-bit ones. The slowest function took 0.2 s.
- Functions found in a sample of 32-bit Windows files: 138,876, before 62,930. Nearly all false ones, such as texts, are gone.
- The Rust view knows where the stack is at the end of about 89% of the 32-bit functions in a sample, before 39%.
- 122,481 more damaged copies did not crash the tool, also of Cygwin and MinGW programs.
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
- Rust view: types.
- Compare two saved memory snapshots (`.dmp`): what changed?
- Recognise functions of other compilers (MinGW, Rust, Go) and older libraries of Microsoft.
- Prove who signed, not only whether the signature belongs to the file.
- Programs for the Mac (Mach-O).

## Known problems
- Rust view: instructions of the newest processors with 64-byte registers (AVX-512) stay as they are.
- Comparing: functions that changed a lot, and whose neighbours and callers did too, count as gone and new.
- Emulator: it does not know AVX, the old decimal instructions (`fld`) and MMX. Windows functions that write into memory, such as `GetLocalTime`, change nothing there. Errors that a program catches itself (`__try`) are not followed.
- Rust view: instructions that work on many numbers at once, and the old decimal instructions of 32-bit programs (`fld`), are still machine code. Decimal arguments and results of calls are not shown at the call.
- Rust view: arguments of calls to functions of the program itself are guesses. In 32-bit programs, those in registers are missing at the call.
- Rust view: the name of a variable belongs to an address. If a later version of the app reads a function differently, a name can be lost.
- Rust view: saved registers are hidden. If a calculated address could lead to them, a note says so, but not if the address was changed in another way than adding or subtracting.
- 32-bit programs: functions that are only reached in unusual ways can be missing.
- Packed programs: recognised by the names and marks that packers are known to leave. Tried with invented files and with one old packed library, not with a file straight from UPX or another packer. Nothing is unpacked.
