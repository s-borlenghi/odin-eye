# State

At most one page. `/check` keeps it up to date.

## Now
Goal: a complete tool. A Rust view that reads like written code came in 2.1.0, a debugger that the user has to choose in 3.0.0, an easier tutorial and a calmer window in 3.1.0, a right-click menu, wider panels and a list of all keys in 3.2.0, structures, lists and types in the Rust view in 3.3.0, and the search for values in the memory of a running program in 3.4.0. There the debugger also stops when a place in memory is used. In 3.5.0 it joins programs that run already. In 3.6.0 structures and their fields can have names, and other functions know them again. Since 3.3.0 the texts speak of "the system" where they do not mean only Windows. The next goal is depth: what people use Ghidra, x64dbg and Cheat Engine for.

| Step | Who | State |
|---|---|---|
| QA of 1.0.0: overview, guide, Rust view with decimal numbers, help beside the code | engineer | open |
| Look at the app on a real Mac and on Linux | engineer | open |
| Read the translations: Italian by the engineer, the others by people who speak them | engineer | open |
| Read and understand the code: `src/pe/`, then `src/analysis/code/` | engineer | open |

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
| 9 | Programs for Linux (Intel and AMD) | done |
| 10 | The guide: read every lesson again, and add a tutorial that shows in the app where to look | done |
| 11 | Code for 64-bit ARM processors: list, graph, Rust view, comparing | done |
| 12 | Rust view: functions in one piece, results where they are decided, fewer labels, divisions, no copies | done |
| 13 | Debugger for Windows: breakpoints, steps, registers, memory, calls, threads. Only after a question | done |
| 14 | Rust view: types, such as structures and lists | done |
| 15 | Debugger for Linux | next |
| 16 | Easier tutorial, a calmer window with a menu that can be folded, and an installer that updates | done |
| 17 | Window: right-click menu, panels that can be made wider, a list of all keys, only the texts that code uses | done |
| 18 | Texts that are not only about Windows | done |
| 19 | Debugger: search the memory of the program for a value, and search again for what changed, grew or stayed. Change a value, or hold it | done |
| 20 | Debugger: stop when a place in memory is read or written, and breakpoints with a condition | done |
| 21 | Debugger: join a program that already runs, after a question | done |
| 22 | Rust view: rename structures and fields, and know them again in other functions | done |
| 23 | Programs for the Mac (Mach-O) | open |
| 24 | Scripts, so that others can add to the tool | open |
| 25 | Easier to read: larger text, more contrast, buttons in line, and every page measured in all eight languages | done |

## Checked
On this computer with Windows, in eight languages and a small window. Older numbers are in the history of this file.

- **Window, 3.7.0:** every page measured in eight languages, in a large and a small window, and with text at 150 % and 200 %: buttons in line, contrast of at least 4.5, no text under 12 points, a name for each control. Not tried with a real screen reader yet.
- **Reading:** Windows files with no crash, and no change by the last version in 307 of them. Nine real Linux files (C, C++, Rust, Go, 32 and 64 bits), 0.4 s at most. More than 200,000 damaged copies of Windows files and 10,625 of Linux files: no crash.
- **Rust view:** millions of random programs did the same before and after simplifying, with the rules of both systems. Lines that are still machine code: 0.14% in 64-bit Windows files, 0.26% in 32-bit ones, 0.3% or less in most Linux ones, 2.3% in one with much AVX-512.
- **Rust view, 2.1.0:** 400,000 random programs did the same before and after. 61,000 functions of 560 real files: no crash, 0.17 s at most. In the same 10,000 functions there are 18% fewer lines with a label, and 61 instead of 165 functions are a `match` over addresses.
- **Rust view, 3.3.0:** 237,472 functions of 143 real files, for Windows and for Linux on ARM: no crash, 0.3 s at most. 839,890 places in memory are fields now, and 784,833 are still `read` or `write`. In random programs each field was exactly the address that it replaces.
- **Names of structures, 3.6.0:** 10,000 random changes of names in 136 real files: none was lost, 0.7 s at most, 0.01 s on average. 140,284 functions of 143 files written again: no crash, 0.3 s at most. Half of the names reach only one function, one in ten reaches 5 to 10 or more.
- **ARM:** the Rust compiler made ARM code from 7,400 random functions, with five settings. The Rust view translated it, and the calculated results were those of the original in all 57,432 comparisons, before and after simplifying. Functions with calls or some instructions for several numbers were skipped. 96,000 random programs did the same before and after simplifying. Eleven real files for Windows and Linux (C++, Rust, Go, up to 60 MB): 1.5 s at most, and 0.03% of the lines or less are still machine code. 19,000 damaged copies: no crash.
- **Window, 3.2.0:** 1,700 random clicks, keys, right clicks and texts in the real window, with files for Windows and Linux: no error and no empty page.
- **Emulator:** random instructions of 275 kinds gave the same as the processor of this computer, for 64-bit code. 32-bit code has only fixed tests.
- **Debugger:** all its tests 300 times in a row, each with 120 stops of a program with four busy threads. Eleven tools of Windows, with 64 and 32 bits, hidden or not: each ended with the same number as without the debugger, three of them also after 3,000 single steps. In a 64-bit program, the list of calls was complete at each of 130,000 steps. Notepad in the real window.
- **Finding a value, 3.4.0:** in the real window with an invented program that counts: found without knowing the value, changed, held, and ended by a changed number. The character map of Windows, also with 3 million places. 64-bit and 32-bit programs in the tests.
- **Watching memory, 3.4.0:** in the real window, the debugger named the instruction that changes a number, and a breakpoint stopped at exactly the 50th time. In the tests: old and new value, new threads, threads that are just beginning (36 rounds), and 32-bit programs.
- **Joining, 3.5.0:** joined and left a counting program 1,500 times in a row, also in the moment when it reached a breakpoint or a watched place: it always counted on.
- **Tutorial:** played from the first to the last task in the real app by pressing only what the pointer shows, in English, Italian, German and Chinese, and in a small window.
- **Names:** 50,606 of 52,962 functions got the right partner in another version of their file, 271 a wrong one. All recognised library functions that could be checked had the right name.
- **Signs:** tried with 18,772 honest Windows files, not with malware. Those for Linux only with a few honest files.
- **Installer for Windows:** updated an older version with the app open, said no, and an older version over a newer one. For one user; for everybody it is the same code, but it was not tried.
- **Not tried:** the app on a real Mac or Linux desktop, the dialogs that choose a file, the descriptions of instructions for several numbers against a processor.

## Ideas, not decided
- Debugger: debug a library alone.
- Emulator for ARM code.
- Compare two saved memory snapshots (`.dmp`): what changed?
- Recognise functions of other compilers (MinGW, Rust, Go) and older libraries of Microsoft.
- Prove who signed, not only whether the signature belongs to the file.
- Linux: names of functions in Go programs, and the system calls of programs without libraries.

## Known problems
- ARM: no emulator, and no library functions are recognised. Instructions for registers of any length (SVE) are shown as unknown.
- Debugger: on ARM computers it does not work. If Odin Eye itself is ended by force, breakpoints stay in a program that was joined, and it ends when it reaches one. A breakpoint at a Windows function reaches a library that is loaded later only after the next pause. A program that checks its own code sees the breakpoints. What the system itself reads or writes for the program does not stop at a watched place. In 32-bit programs the list of calls is partly a guess.
- Linux: 32-bit programs that can be anywhere in memory find their data through a register, so texts are not connected to the code. Some jumps of a `switch` are not understood. `main` is not found in every program that holds the C library `musl`. Blocks that only run after an error (C++ and Rust) are counted but not shown.
- Rust view: instructions of the newest processors with 64-byte registers (AVX-512) stay as they are.
- Comparing: functions that changed a lot, and whose neighbours and callers did too, count as gone and new.
- Emulator: it does not know AVX, the old decimal instructions (`fld`) and MMX. Windows functions that write into memory, such as `GetLocalTime`, change nothing there. Errors that a program catches itself (`__try`) are not followed.
- Rust view: decimal arguments and results of calls are not shown at the call.
- Rust view: arguments of calls to functions of the program itself are guesses. In 32-bit programs, those in registers are missing at the call.
- Rust view: the name of a variable belongs to an address. If a later version of the app reads a function differently, a name can be lost.
- Rust view: a named structure is followed through direct calls and places in the data, but not through calls whose target is only known when the program runs. A structure that stands inside of another one, and not behind an address, is shown as fields of the outer one. On ARM, a function that gives back nothing still ends with `return x0;`, and so does one for Intel if each way writes `rax` for something else.
- Rust view: saved registers are hidden. If a calculated address could lead to them, a note says so, but not if the address was changed in another way than adding or subtracting.
- 32-bit programs: functions that are only reached in unusual ways can be missing.
- Packed programs: recognised by the names and marks that packers are known to leave. Tried with invented files and with one old packed library, not with a file straight from UPX or another packer. Nothing is unpacked.
