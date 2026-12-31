# odin-eye

Looks inside Windows program files (`.exe`, `.dll`, `.sys`): what they are, which functions they have, what their machine code does and what is unusual about them. For people who want to understand a program, or find out whether it is harmful, before they run it.

There is a desktop app, a command line tool and a Rust library. All of them only read files: **nothing in them is ever run**.

![A function of notepad as Rust](docs/images/rust.webp)

| | |
|---|---|
| ![What a program is, and what is unusual about it](docs/images/overview.webp) | ![The ways through a function](docs/images/graph.webp) |
| **Overview:** what it is, and what is unusual | **Graph:** decisions and loops |
| ![A lesson with a numbered picture](docs/images/guide.webp) | ![The bytes 4D 5A were found in 7 places](app/public/guide/search.webp) |
| **Guide:** lessons that you try yourself | **Search:** bytes, texts and numbers |

## Install

Download one of these from [Releases](https://github.com/s-borlenghi/odin-eye/releases/latest). You need 64-bit Windows 10 or 11.

- **`odin-eye-…-setup.exe`** installs the desktop app for your user. It needs no administrator rights.
- **`odin-eye-…-portable.zip`** has the desktop app and the command line tool. Unpack it and start `odin-eye-app.exe`.

The files have no paid signature, so Windows may warn you: choose "More info", then "Run anyway". To be sure that your download is the right one, compare `Get-FileHash <file>` with `SHA256SUMS.txt`.

## The desktop app

- **Overview:** what the file is, its fingerprint, its sections, and signs that are worth a closer look.
- **Code:** all functions with their names, sizes and uses. Each one as a list, as a graph or as Rust, with the texts and functions it uses. Follow a call with a double click, and go back with Alt+Left.
- **Rust view:** a simple decompiler of our own. It turns machine code into calculations, `if`, `while` and `match`, by fixed rules and without AI.
- **Texts, imports, exports:** long lists that can be filtered and sorted, and who uses each entry.
- **Search:** bytes with unknown parts (`48 8B ?? 0?`), texts and numbers, in the whole file.
- **Bytes:** the file as it is.
- **Notes:** your own names and comments. They are stored apart from the file, which is never changed.
- **Assistant:** asks Claude to explain a function, write it as Rust, or judge the program. You see and can change the text before it is sent. It needs your own API key.
- **Guide:** thirteen short lessons with pictures, with or without AI, and an exercise with notepad.

| Key | What it does |
|---|---|
| Ctrl+O | Open a file, also while another one is open; you can also drop it on the window |
| Ctrl+G | Go to an address or name |
| Enter, or a double click | Follow |
| Alt+Left, Alt+Right | Back and forward |
| Space | Switch between list, graph and Rust |
| N, `;` | Name the function, comment the line |
| Ctrl+wheel | Zoom the graph |

### Privacy

Everything happens on your computer. Only the assistant uses the internet, and only when you press Send: then the text that you see, with fixed instructions on how to answer, goes to Anthropic. The name and folder of the file are not added to it. The API key is kept in the Windows credential store: Windows encrypts it for your user, and the app never writes it to a file. As with every saved password, a harmful program that already runs as your user could still ask Windows for it, so delete the key when you no longer need it.

## The command line tool

```text
odin-eye [options] <file>

  --header     show only the header
  --sections   show only the sections
  --imports    show only the libraries and functions the program asks for
  --exports    show only the functions the file offers to others
  --signs      show only what is unusual about the file
  --help       show the help
  --version    show the version
```

`#7` in a list is a function that is asked for by number, not by name.

Exit codes: `0` fine, `1` the file cannot be read, `2` wrong options.

## Build

Install [Rust](https://rustup.rs), then build the command line tool, `target/release/odin-eye.exe`:

```text
cargo build --release
```

The app also needs [Node.js](https://nodejs.org) 24 and the C++ build tools of Visual Studio. It becomes `target/release/odin-eye-app.exe`:

```text
cd app
npm install
npx tauri build --no-bundle
```

On Windows, `run.cmd` in the main folder does this and opens the app. `run dev` updates it while you work on the code, `run test` runs all tests, and `run package` makes the installer and the zip file.

## Use it as a library

```rust
use odin_eye::analysis::{Program, list_function};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let program = Program::read(std::fs::read("program.exe")?)?;

    for function in &program.code.functions {
        let name = program.name_of(function.start).unwrap_or_default();
        let listing = list_function(&program, *function);
        println!("{name}: {} lines", listing.lines.len());
    }
    Ok(())
}
```

## How fast it is

A file is analysed once, in O(n) steps for n bytes plus sorting. After that each question is a binary search, O(log n). Lists only draw the rows that can be seen. Measured on one computer:

| File | Functions | Time |
|---|---|---|
| 13 MB | 42,000 | 0.1 s |
| 383 MB | 1,700,000 | 4 s |

## What it does not do

- It does not run, debug, unpack or decrypt programs. For a packed program it shows only what the packer left visible.
- The Rust view is a help for reading and cannot be compiled. Variables are still registers, there are no types, and the arguments of calls are guesses. Instructions that it does not know, such as calculations with decimal numbers, stay as `asm!`. The assistant writes nicer code, but that is a guess of an AI. For exact work use a tool such as [Ghidra](https://github.com/NationalSecurityAgency/ghidra).
- It shows code for Intel and AMD processors only, not for ARM or .NET.
- It does not list delay-loaded functions, or functions that a program looks up while running.
- A 32-bit program has no table of its functions, so some of them can be missing.
- The signs are reasons to look closer, not proof. A file without signs can still be harmful.

**Studying malware:** keep it in a virtual machine that has no access to your files and network. odin-eye does not run it, but one wrong double click does.

## Working on it

The rules are in [AGENTS.md](AGENTS.md), the next steps in [docs/state.md](docs/state.md), the decisions in [docs/decisions.md](docs/decisions.md), and the commands `/study`, `/design`, `/step` and `/check` in `.claude/skills`.

## About me

I am **Salvatore Borlenghi**, software developer and project analyst. More about me and my work: [s-borlenghi.github.io](https://s-borlenghi.github.io/).

## Licence

MIT, see [LICENSE](LICENSE).
