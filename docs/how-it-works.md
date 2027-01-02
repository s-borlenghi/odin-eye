# How it works

For people who want to change the code. `AGENTS.md` lists every folder and what its files do; this page says how they work together.

## The three parts

```mermaid
flowchart LR
  file[Program file] --> pe["src/pe for Windows<br>src/elf for Linux<br>read the format"]
  pe --> analysis["src/analysis<br>finds functions, texts, signs"]
  analysis --> cli["src/cli<br>command line"]
  analysis --> app["app/src-tauri<br>answers questions"]
  app <--> page["app/src<br>the page in the window"]
  app --> debugger["debugger<br>runs a program, only after a question"]
```

- **The library** (`src/pe`, `src/elf`, `src/analysis`) does all the work. It prints nothing and knows nothing about the app.
- **The debugger** (`debugger/`) is a package of its own, and only the app uses it. So the library and the command line tool cannot run anything.
- **The command line tool** (`src/main.rs`, `src/cli/`) prints what the library found, as text or as JSON.
- **The desktop app** has two sides. The Rust side (`app/src-tauri`) keeps the open file in memory. The page (`app/src`) only draws, and asks for what it needs.

## What happens when a file is opened

`read_contents` in `src/lib.rs` looks at the first bytes and lets `src/pe` or `src/elf` read the lists. Both give the same `Contents`. What only Linux files say is in its field `extra`. `Program::read` in `src/analysis/program.rs` does everything once, in this order:

1. **Header and sections.** If this fails, the file is refused with an `Error`. `other.rs` then says what it is instead, for example a web page.
2. **Imports and exports.** Libraries that are loaded later are in a second list, and come last in `imports`. If one of these lists is damaged, it stays empty, a line goes into `problems`, and the rest goes on. Malware is often damaged on purpose.
3. **Code.** `code/intel.rs` starts from the function table, the start address, the exports, the addresses in data and the functions that Windows lists for its protection (`src/pe/load_config.rs`), and follows each call. Then it looks between the functions; what it finds there must look like code. A bit for each byte remembers what was read, so nothing is read twice.
4. **Texts.** Letters inside of machine code are left out. That is why this comes after the code.
5. **Names**, from imports, exports and small functions that only jump to an import. `code/start.rs` looks for `main` in what runs first.

**Linux files** have two descriptions of their parts: segments, which the system uses, and sections, which may be missing or wrong. `header.rs` takes the sections only if they fit the segments. Functions come from the symbols and from the data for cleaning up after errors (`frames.rs`). Calls to libraries go through small functions; `stubs.rs` gives them the name of their target. Addresses that the loader writes are known from `dynamic.rs`, so the emulator has them too.

Many compilers call an import through a small function that only jumps there. `Program::uses_of` leaves it out, so the list of uses shows the code that really needs the import.

After that every question is a binary search. The listing, the graph and the Rust view of a function are made only when somebody looks at it.

**Code for ARM** has a reader of its own, `src/analysis/code/arm/`, which gives the same result as `intel.rs`. Every instruction has 4 bytes, so an address needs two of them: first the page, then the place in it. The reader therefore remembers what each register holds. On Windows a function can have several entries in the function table; `function_table.rs` joins them.

## Two kinds of numbers

| Name | What it is | Example |
|---|---|---|
| `position` | Where something is in the file | `0x400` |
| `address` | Where it is in memory, **counted from the image base** | `0x1000` |

`src/pe/layout.rs` turns one into the other. The image base is only added when an address is shown. A 64-bit address does not fit into a number of JavaScript, so the page gets the image base as text and adds it with `BigInt` (`lib/format.ts`).

## How library functions are recognised

`recognise/known.rs` calculates a number from the bytes of a function and looks it up. Addresses in the code are left out, because they differ in each program. A function that only passes its arguments on looks like many others, so it needs more bytes of its own. What the file itself says (exports, imports) counts more, and a name of the user counts most.

For another version of a library: `cargo run --release --example learn -- 64 <libraries> 32 <libraries> > src/analysis/recognise/known.txt`. Then check the names against the map of a linker (`/MAP`) and against the exports of Windows files: a wrong name is worse than none.

## How the Rust view is made

Compilers cut functions into pieces and move the rare ones away. `code/pieces.rs` finds them, and the list, the graph and the Rust view show them together.

`src/analysis/pseudocode/` works in steps, by fixed rules:

1. `lift/` turns each instruction into simple steps, such as "`eax` becomes `ecx + 4`". What it does not know stays visible as machine code. `decimals.rs` does the same for decimal numbers in `xmm0` to `xmm15`. Such a register can hold several numbers, so it first finds out which parts are still needed. `floats.rs` translates the older decimal numbers of 32-bit programs: it follows how high their pile is, so that each place keeps one name, such as `float_1`. If the height is not certain, the instructions stay as they are. `wide.rs` describes instructions for several numbers at once, such as `f32x4(xmm0) + f32x4(xmm1)`: a text with places for values, whose inside is not simplified.
   For ARM, `arm.rs` and `arm_wide.rs` do this step. All others are the same for both. In the table of registers `sp`, `x29` and `x0` have the places of `rsp`, `rbp` and `rax`.
2. `flow/` puts calculations together and removes what nobody uses. `parts.rs` forgets the old value of a register that is only partly written, if nobody looks at the rest. `value.rs` does the arithmetic, and `divide.rs` finds the divisions that a compiler wrote as multiplications. `protection.rs` leaves out how a compiler guards the end of the stack. What is about calls is in `calls/`. In 32-bit programs `stack.rs` and `pushes.rs` follow the stack, and `arguments.rs` knows how many arguments library functions take. `rules.rs` says which registers hold arguments and which ones a call must keep: this differs between Windows and Linux.
3. `structure.rs` finds `if` and loops in the jumps. To need fewer labels, `flow/ends.rs` and `flow/entries.rs` write short blocks twice before step 2: an end such as `return 0;` for each way that leads to it, and the block where a loop is entered a second time. Where an end had a label is only known afterwards, so the function is then written again.
4. `variables.rs` finds out which values belong together: `rax` can hold a file first and a number later, and those are two variables. A copy in another register that always holds the same is one with the first. It names them after the Windows functions that use them (`windows.txt`, `linux.txt`), otherwise after their register. The user's own names come from the notes. A name belongs to the place where the variable gets its first value, so it survives when other names change.
5. `types.rs` finds structures and lists. Variables, places on the stack and fields that get the same value are joined, and what stands behind them too. Moving on by too short steps, or two kinds of use at once, takes a type away: then `read` and `write` stay. A type is only another way to write the same address, and the tests with random programs compare both.
   `known.rs` has the structures that the user gave names to. In one function, a structure is called by what holds its address, such as `1@start` for the first argument. From there the calls are followed: first up to those who give the address to this function, then from all of them down to the functions that they give it to. Never down and then up again: a function that frees memory takes any address, and would make all structures one. Functions that use no field of it are left out, and so are those whose fields do not fit.
6. `write.rs` writes the text.

Three tests run random code before and after step 2, for 64-bit, 32-bit and ARM programs, and check that both do the same. They also check that no value is ever read from the wrong variable. They cannot find a wrong description of an instruction, so each one needs a test with the expected text.

The help beside the code comes from the page: `lib/code/explain.ts` reads the finished line and says what it does, and `lib/code/knownFunctions.ts` knows what common Windows functions do. A new kind of line in `write.rs` needs a rule there.

## How the emulator works

`src/emulator/` has an invented processor and invented memory. The file is put into memory as its system would do it, but each page is only read when it is used. Everything else (stack, own data of the thread, memory that the program asks for) is in one place beside it.

- **A step** decodes one instruction and calculates it. Each change of memory is written down, so the step can be taken back. If something is wrong, the step never happened, and the reason is kept.
- **Imports** lead to invented addresses. `windows.rs` does what a few harmless functions would do. For all others the machine stops with a question.
- **Limits:** 64 MB of memory, 50,000 steps to go back, 4096 repetitions in one step. The app stops a long run after 1.5 seconds and shows where it is.
- An instruction that is not known stops the machine. It never guesses.

## How the debugger works

Windows tells only one thread what a program does: the one that started it. So `debugger/src/windows/mod.rs` is a thread of its own. `Debugger` sends it questions, and it writes what it knows into a `Snapshot`.

- **Before it runs:** the page asks the user once for each file, and `debug.rs` checks that the file on the disk is still the one that was opened. The program starts inside of a job object. When the debugger is gone, for whatever reason, Windows ends the program and everything that it has started.
- **A breakpoint** is the byte `0xCC`, written over the first byte of an instruction. To go on from there, the old byte is put back, the thread does one step while all others wait, and the breakpoint is written again. Reading memory shows the old byte.
- **Step over** and **step out** write a breakpoint for once behind the call. It only counts for the same thread and not deeper in the stack, so functions that call themselves are no problem.
- **Errors** are given to the program after the user has seen them, because it may handle them itself. Errors that languages such as C++ use all the time do not stop; they are in the list of what happened.
- **Several threads** can report something at the same moment, and a report can come late, after a breakpoint is gone or a step was given up. Each of these cases has a comment. The test `busy_threads_survive_everything` finds mistakes here, but some only after a hundred rounds: after a change, run it again and again for some minutes.
- **The list of calls:** 64-bit programs describe for each function how it moves the stack (`frames.rs` follows that). 32-bit ones do not, so there it is partly a guess.
- **Finding a value:** `search.rs` reads all memory that the program may change and keeps each page with a match as it was, with one bit for each place. The next search reads only these pages again and compares. It knows nothing about Windows, so its tests use invented memory. In the app, `memory.rs` turns what the user writes into bytes and back.
- **Holding a value:** the thread of the debugger writes the value again about 50 times a second. Between two times the program can see its own value.
- **Stopping when a place in memory is used:** the processor does it, with four registers of each thread, so the program stays as fast as before. It reports it after the instruction, in the same way as a single step. A thread that is just beginning gets its registers from Windows and forgets ours, so all threads are told a second time a moment later (`YOUNG`).
- **Conditions:** `condition.rs` reads and calculates them. If one is not true, the program goes on like from any breakpoint. That takes much longer than the instruction itself, so a breakpoint in a busy loop makes the program slow.
- **Joining a running program:** Windows then reports everything that is loaded, and calls the debugger from a thread of its own. Such a program has no job object and must survive. So leaving takes back all breakpoints and watches first and lets the program run for a moment while the debugger still listens: a report that comes too late would end it. The app leaves it too when its window closes (`main.rs`).
- **Addresses:** Windows loads a program somewhere else each time. `debug.rs` translates: the page shows the addresses of the file, and values are the real ones.

## How the page works

- `state/workspace.ts` holds what all pages share: the open file, the history, and problems.
- The window is drawn by a browser. `lib/browser.ts` and `components/frame/ContextMenu.tsx` keep its own menu and keys (reload, print, find) out of the app. Only fields for text keep the menu of the system, because a page may not paste.
- **Right click:** the pressed line or row calls `offer` in `lib/menu.ts` with its items, and `ContextMenu.tsx` shows them. A new place needs nothing else.
- **Panels:** `components/shared/Splitter.tsx` stands in the gap beside a panel, and `lib/panels.ts` keeps the width.
- A new key belongs in `lib/shortcuts.ts` too, which is the list that F1 shows.
- `api.ts` has one function for each question to the Rust side. The answers have the same names in `commands.rs` and `views.rs`.
- **Long lists** can have a million rows. The page gets only their numbers, and then the rows that can be seen, piece by piece (`state/useChunks.ts`, `lib/pieces.ts`, `components/shared/LongList.tsx`).
- `components/frame/` is around each page, `components/code/` shows code, and `components/shared/` is used by several pages.
- `lib/` has the logic that needs no window, and `lib/code/` the part about code. Put new logic there: it can be tested with `npm test`.

## The tutorial

`app/practice/practice.rs` is a small program that was written only for it. `practice.bin` is made from it by hand (the command is at the top of the file) and is part of the app. It is opened from memory, so nobody can start it by mistake.

The tasks are in `app/src/guide/practice.ts`, in chapters: what to find, the steps that lead there, and how the app knows that it is done. Each step is known by what is on the page (`needs`), so the panel follows the user, also backwards. `PracticePanel.tsx` shows the task below each page and points to the next place, `TutorialPage.tsx` lists all tasks. The places in the program are fixed numbers there. A test in `commands.rs` says which ones are wrong after the program was made again.

## Common changes

**A new instruction for the emulator:** add it in `integers.rs` or `decimals.rs`. Compare it with a real processor on invented code before you trust it: flags and results that are no number are easy to get wrong.

| You want to | Do this |
|---|---|
| Change how functions of two versions are paired | `Matcher::run` in `src/analysis/versions/compare.rs` has the order of the steps. Measure with files that have names: hide the names, and see how many pairs are right |
| Add a packer | Add its section names to `SECTION_NAMES` in `src/analysis/recognise/packed.rs` |
| Add a sign | Add a `Rule` in `src/analysis/recognise/signs.rs` (`RULES` for Windows, `LINUX_RULES` for Linux): one function of each group must be there. Add its two texts to each file in `app/src/languages/` |
| Add a text to a page | Write `t('The English text')`, and add it to each language file. `npm test` says what is missing |
| Explain another Windows function | Add its name to a group in `app/src/lib/code/knownFunctions.ts`. A new group needs a translation |
| Add a language | Add it to `LANGUAGES` and `FILES` in `languages/index.ts`, draw its flag in `components/frame/Flag.tsx`, and translate a copy of `it.json` |
| Add a question to the Rust side | Write it in `commands.rs`, name it in `main.rs`, and add it to `api.ts` |
| Add a lesson | Add it to `app/src/guide/lessons.ts`. Its pictures belong in `app/public/guide/` |
| Read another file format | It becomes a module beside `src/pe`. Write the decision into `docs/decisions.md` first |

## How it is tested

- `cargo test` uses small invented files from the `testing.rs` files in `src/pe`, `src/elf` and `src/analysis/code`. Some tests damage each byte of them, one after the other: nothing may crash.
- `cargo run --release --example damage -- <folder>` reads damaged copies of the programs in a folder. Use it after a change in `src/pe` or `src/analysis`. It prints the number of each copy that crashed; the same folder gives the same copies.
- `cargo test -p odin-eye-debugger` and two tests of the app run small invented programs in the debugger, on Windows only.
- `npm test` checks the logic of the page and that each language is complete.
- GitHub runs all tests on Windows, macOS and Linux after each push to `main`.
- `run test` runs everything on your computer.
