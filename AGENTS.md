# odin-eye

A desktop app, command line tool and Rust library that show what is inside program files for Windows and Linux, on Windows, macOS and Linux, for people who want to understand a program or find out whether it is harmful. It only reads files. An emulator can calculate single functions on an invented processor.

## Roles
- **The engineer** makes the decisions, writes new code and core logic, builds, tests, does the QA and commits.
- **The assistant** (Claude or Copilot) researches, suggests, prepares the code for one step and reviews. It changes code only for mechanical work, when asked with `/step do`. It keeps the documentation up to date.
- Short replies in simple words. One module and one goal per session.

## Skills
`/study` understand -> `/design` decide -> `/step` implement -> `/check` review and QA

## Rules
- One purpose per change. Clean-up and new behaviour never share a commit.
- A bug fix comes with a test that fails without it.
- The engineer understands every line before it goes in.
- Files are only read. Nothing in them ever runs on the real processor. Only the emulator calculates code from a file, when the user asks, and nothing in it reaches files, the internet or other programs.
- No file may crash the tool. Read bytes only through `src/pe/bytes.rs`, and return an `Error` instead of `unwrap` or `bytes[..]`. Tests may use both.
- Limit everything whose size comes from the file.
- Text from a file is escaped before it is printed: it could send commands to the terminal.
- The library in `src/` prints nothing and knows nothing about the app. Only `src/main.rs` and `src/report.rs` print.
- Work on a whole file takes O(n) or O(n log n) steps, and a question about one address O(log n). Say it in a comment where it is not obvious.
- The page in `app/src` shows text from a file only as text, never as HTML.
- The app sends nothing to the internet. A question for an AI is only shown and copied, without file names or folders in it.
- No dependencies without a decision in `docs/decisions.md`.
- Tests use small invented files. Never add real programs, or names and paths from them.

## Git workflow
- `main` always builds and passes the tests.
- One branch per goal: `feature/<name>`, `fix/<name>` or `refactor/<name>`.
- One commit per step, only after `/check` and the engineer's QA. It must build on its own.
- Commit message: what changed and why, in one line. Example: `Fix: empty input no longer crashes the parser`
- The assistant suggests the commit message. It does not commit, push, merge or rewrite history unless asked. No co-author line.
- Merge into `main` when the goal is done and the QA has passed. Then delete the branch, here and on GitHub: its commits are in `main`.
- `run release` publishes a version. The commits since the last one decide the number: `Add:` or `Remove:` is a minor step (0.1.0 to 0.2.0), anything else a patch (0.1.0 to 0.1.1). The engineer can choose with `run release major`. Never write the number by hand.

## Modules
| Place | Purpose |
|---|---|
| `src/pe/bytes.rs` | Reads numbers from bytes; also the small invented file for the tests |
| `src/pe/headers.rs` | What the file is and which machine it is for |
| `src/pe/sections.rs` | The section table |
| `src/pe/layout.rs` | Turns a memory address into a file position and back |
| `src/pe/names.rs` | Reads names, and limits how much memory they take |
| `src/pe/imports.rs` | The libraries and functions that a program asks for |
| `src/pe/exports.rs` | The functions that a library offers |
| `src/pe/function_table.rs` | Where the functions of 64-bit programs start and end |
| `src/pe/relocations.rs` | The places in data that hold an address |
| `src/pe/debug.rs` | What the compiler left for its debugger |
| `src/pe/load_config.rs` | The functions that Windows lists for its protection |
| `src/pe/signature.rs` | Who signed the file, as the file says it; not checked |
| `src/pe/contents.rs` | What the lists of a file say, in one form for both systems |
| `src/pe/other.rs` | Says what a file is that is no program |
| `src/pe/error.rs` | What can be wrong with a file |
| `src/elf/` | The same for Linux: `header.rs` reads the parts, `dynamic.rs` what the loader needs, `symbols.rs` the symbols, `frames.rs` where functions start and end, `stubs.rs` the calls to libraries, `names.rs` makes names of C++ and Rust readable, `testing.rs` has the small invented file |
| `src/analysis/program.rs` | Everything that is known about one file, and its names |
| `src/analysis/code.rs` | Finds functions, and who refers to what |
| `src/analysis/arm/` | The same for ARM: `code.rs` finds functions, `text.rs` writes an instruction, `mod.rs` knows where it leads |
| `src/analysis/start.rs` | Finds `main` |
| `src/analysis/listing.rs` | The lines of one function, and the ways through it |
| `src/analysis/pseudocode/` | Writes a function as Rust: `lift.rs` translates instructions, `decimals.rs` those for decimal numbers, `floats.rs` the older ones of 32-bit programs, `wide.rs` describes those for several numbers at once, `arm.rs` and `arm_wide.rs` do all this for ARM, `value.rs` calculates, `flow.rs` simplifies, `parts.rs` knows which bytes of a register are needed, `stack.rs`, `pushes.rs` and `arguments.rs` follow the stack and the arguments, `structure.rs` finds `if` and loops, `variables.rs` separates and names the variables, `windows.rs`, `windows.txt` and `linux.txt` know the arguments of library functions, `rules.rs` the rules for calls, `write.rs` makes the text |
| `src/analysis/compare.rs`, `difference.rs` | Finds the same functions in two versions of a program, and shows line by line what changed in one |
| `src/analysis/texts.rs` | Finds readable texts |
| `src/analysis/known.rs`, `known.txt` | Recognises functions of the C and C++ libraries that are built into a program |
| `src/analysis/search.rs` | Searches for bytes, texts and numbers |
| `src/analysis/signs.rs` | What is unusual, and why it matters |
| `src/analysis/packed.rs` | Recognises packed programs, and data behind the end of a program |
| `src/emulator/` | Calculates code on an invented processor: `mod.rs` takes steps forwards and back, `memory.rs` knows who owns each address, `integers.rs` and `decimals.rs` have the instructions, `windows.rs` what a few harmless library functions do |
| `src/options.rs` | Reads the command line |
| `src/report.rs` | Turns the result into text |
| `src/json.rs` | Turns the result into JSON, for other programs |
| `src/main.rs` | Connects them and sets the exit code |
| `tests/program.rs` | Runs the finished program |
| `examples/learn.rs` | Makes `known.txt` from the libraries of a compiler |
| `examples/damage.rs` | Reads damaged copies of real files, to find crashes |
| `app/src-tauri/src/` | The app behind the window: `commands.rs` answers the page, `lists.rs` the long lists, `machine.rs` moves the emulator, `notes.rs` stores names and comments, `versions.rs` compares with an older file, `folders.rs` brings notes of old versions to their new folder. `installer.nsh` adds to the installer for Windows |
| `app/practice/` | The small program that the tutorial is about, and its source |
| `app/src/` | The page: `workspace.ts` is what all parts share, `api.ts` all questions to the app, `kept.ts` what a page remembers, `lib/` logic without a window, `guide/` the lessons and the tasks of the tutorial, `languages/` the translations (a new text needs one in each file; a test finds missing ones), then `components/`, `pages/` and `styles/` |

## Commands
```
cargo run -- <file>
cargo test
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo run --release --example damage -- <folder> [seconds]
```
In `app/`:
```
npx tauri dev
npm test
npm run build
cargo test -p odin-eye-app
```
The app only compiles after `npm run build`.

## Read only when needed
- `docs/how-it-works.md`: how the parts work together, and what to do for common changes
- `docs/state.md`: where we are and the next steps
- `docs/decisions.md`: what was decided or refused, and why
