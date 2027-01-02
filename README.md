<div align="center">

<img src="app/src-tauri/icons/128x128.png" width="96" alt="">

# Odin Eye

**See what is inside a program before you run it.**

[![Tests](https://github.com/s-borlenghi/odin-eye/actions/workflows/ci.yml/badge.svg)](https://github.com/s-borlenghi/odin-eye/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/s-borlenghi/odin-eye)](https://github.com/s-borlenghi/odin-eye/releases/latest)
[![Licence: MIT](https://img.shields.io/badge/licence-MIT-blue)](LICENSE)

### [Download for Windows, macOS and Linux](https://github.com/s-borlenghi/odin-eye/releases/latest)

[Install](#install) · [Features](#features) · [Privacy](#privacy-and-security) · [Command line](#command-line) · [Build](#build-from-source) · [Limits](#limits) · [Legal use](#legal-use)

</div>

[![A tour of Odin Eye: a program is opened, its code is shown in three ways, and a function is calculated step by step](docs/images/preview.webp)](https://cdn.jsdelivr.net/gh/s-borlenghi/odin-eye@main/docs/video/odin-eye.mp4)

<div align="center">

**[▶ Watch the video with sound (1 minute)](https://cdn.jsdelivr.net/gh/s-borlenghi/odin-eye@main/docs/video/odin-eye.mp4)**

</div>

Odin Eye is a free, open source tool for reverse engineering. It opens programs for Windows (`.exe`, `.dll`, `.sys` and others, such as `.ocx`, `.scr`, `.cpl`, `.efi` and `.pyd`) and for Linux (ELF files: programs, `.so` libraries and `.node` add-ons) on each of the three systems, and shows their functions, texts, imports and machine code, and points out what is unusual. It is made for people who study malware, check a program they do not trust, or want to learn how programs work.

It only reads files. **Nothing in them runs on your computer, unless you start the debugger and agree.**

## Install

1. Open the [latest release](https://github.com/s-borlenghi/odin-eye/releases/latest).
2. Under **Assets**, download the file for your computer:

   | Your computer | File | How to start |
   |---|---|---|
   | Windows 10 or 11, 64-bit | `…-windows-setup.exe` | Run it, and choose whether to install it for everybody or only for you |
   | Windows, without installation | `…-windows-portable.zip` | Unpack it and start `odin-eye-app.exe` |
   | Mac, macOS 13 or newer | `…-macos.dmg` | Open it and drag Odin Eye to Applications |
   | Linux, 64-bit | `…-linux.AppImage` | Allow it to run (`chmod +x`), then start it |
   | Ubuntu or Debian, 64-bit | `…-linux.deb` | `sudo apt install ./<file>` |

The files are not signed with a paid certificate, so your system may warn you the first time:

- **Windows:** choose **More info**, then **Run anyway**.
- **macOS:** try to open the app once. Then open **System Settings > Privacy & Security** and choose **Open Anyway**.

On Windows the app goes to `C:\Program Files\Odin Eye`, or to `AppData\Local\Programs\Odin Eye` if it is only for you. A version before 1.0 is replaced, and your notes stay.

**Updating:** download the file of the new version and start it the same way. On Windows it says which version you have and asks whether to update it; then it closes the app, replaces it in its folder and opens the new one. On a Mac, drag the new one over the old one. `apt` replaces the old version by itself. Your names, comments and settings stay.

To check your download first, compare its SHA-256 fingerprint with `SHA256SUMS.txt` from the same release.

## Features

![A function of Notepad, shown as Rust](docs/images/rust.webp)

| | |
|---|---|
| ![The overview of a program](docs/images/overview.webp) | ![The graph of a function](docs/images/graph.webp) |
| **Overview:** what the file is, and what is unusual about it | **Graph:** the decisions and loops of a function |
| ![A task of the tutorial](docs/images/guide.webp) | ![A search for bytes](docs/images/search.webp) |
| **Tutorial and guide:** tasks that lead you step by step, and lessons with pictures | **Search:** bytes, texts and numbers in the whole file |
| ![Notepad stopped in the debugger](docs/images/debugger.webp) | ![A function in the emulator](docs/images/emulator.webp) |
| **Debugger:** a real program, stopped where you want | **Emulator:** one function, without running the program |

- **Windows and Linux:** the same views and signs for both, with code for Intel, AMD and 64-bit ARM processors. Names of C++ and Rust functions are shown in a readable form.
- **Three views of each function:** machine code as a list, a graph, or simple Rust code. The Rust view follows fixed rules, names variables after the Windows and C library functions that use them, and lets you rename them. It finds structures and lists, so a line says `rcx.field_10` instead of an address. Give a structure and its fields names, and the other functions that use it show them too.
- **Emulator:** calculates a function step by step on an invented processor, with values that you choose, and can go back. It says why the program would crash, for example because memory is used that was given back. Nothing in it reaches your files or the internet.
- **Debugger (on Windows, for Windows programs):** runs a program for real, 64-bit or 32-bit, and stops it where you want: at a line, at a Windows function such as `CreateFileW`, or at an error. It shows registers, the stack, memory, the list of calls and the arguments of the next one, and you can change values. It finds the place of a value in memory: search, let the program change it, search again. Then you can change or hold it, or let the program stop at the instruction that changes it. Breakpoints can have a condition. It can also join a program that runs already, and leave it again. It asks you before it runs anything.
- **Known functions:** recognises functions of Microsoft's C and C++ libraries inside a program and can hide them, so that the code of the author is left.
- **Two versions:** shows which functions an update changed, added or removed, line by line, and brings your names and comments to the new version.
- **Help beside the code:** choose a line of Rust to read in simple words what it does, and what the system function in it is for.
- **The main function:** finds where the code of the author starts, behind what the compiler added.
- **Find your way:** see who uses each function, text and import, follow calls, and go back.
- **Signs:** unusual things that are worth a closer look, each with an explanation.
- **Signature:** who signed the file, as the file says it, and a warning if the signature was made for another file.
- **Search:** bytes with unknown parts (`48 8B ?? 0?`), texts and numbers.
- **Notes:** your own names and comments. They are stored apart from the file, which is never changed: in `AppData\Local\Odin Eye` on Windows, `~/Library/Application Support/io.github.s-borlenghi.odin-eye` on macOS and `~/.local/share/odin-eye` on Linux. You can export them to a file, and import those of others.
- **Copy for an AI (optional):** choose some lines, a function, an import or a text. Odin Eye writes a question with the facts about it, and you paste it into an AI that you already use, such as Claude or ChatGPT.
- **Tutorial:** thirteen tasks with a small program that was made for them. The app points to each next step, checks what you find, explains it, and shows the answer if you are stuck. Works on all three systems, without another file.
- **Guide:** seventeen short lessons for beginners. They explain the app, its signs, reverse engineering and where to look for an answer.
- **Easy to read:** the text can be made larger, up to twice its size. Lists, code and menus work with the keyboard, a screen reader is told which line is chosen, and the app follows your system if you asked it for more contrast or less motion.
- **Eight languages:** English, Italian, Spanish, French, German, Simplified Chinese, Japanese and Korean. The app starts in the language of your computer, and you can change it at the top right. The command line is in English.

<details>
<summary><b>Keyboard shortcuts</b></summary>

| Key | What it does |
|---|---|
| F1 | Show all keys |
| Right click | What can be done with this line or row |
| Ctrl+O | Open a file. You can also drop it on the window |
| Ctrl+G | Go to an address or name |
| Enter, or a double click | Follow |
| Alt+Left, Alt+Right, side buttons of the mouse | Back and forward |
| Space | Switch between list, graph and Rust |
| N, `;` | Name the function, comment the line |
| V | Name a variable in the Rust view |
| F7, F8, F10 | Emulator: step, step over a call, step out of the function |
| F4, F9, F6 | Emulator: go to the chosen line, run, step back |
| F7, F8, F10, F4, F9 | Debugger: the same |
| F12, F2 | Debugger: pause the program, set or remove a breakpoint |
| Shift+arrow keys, Shift+click | Choose several lines |
| Ctrl+C | Copy the chosen lines |
| Ctrl+wheel | Zoom the graph |
| Ctrl++, Ctrl+-, Ctrl+0 | Larger text, smaller text, normal size. The two letters A at the top do the same |

</details>

## Privacy and security

- **Files stay on your computer.** Odin Eye sends nothing. It has no account.
- **You decide what an AI sees.** "Copy for an AI" only copies a text, which you can read and change first. The name and folder of the file are not added. What you paste into an online AI leaves your computer.
- **The debugger really runs the program.** It can then do everything that it could do after a double click. Odin Eye asks you first for each file, ends the program with everything that it started when you close it, and cannot undo what it did.
- **Study malware in a virtual machine** that has no access to your files and network. Without the debugger, Odin Eye does not run the file, but one wrong double click does.

## Command line

`odin-eye` is in the zip file for Windows, and in the `…-command-line.tar.gz` files for macOS and Linux.

```text
odin-eye [options] <file>
odin-eye --compare [--json] <old file> <new file>

  --header     show only the header
  --sections   show only the sections
  --imports    show only the libraries and functions the program asks for
  --exports    show only the functions the file offers to others
  --signs      show only what is unusual about the file
  --compare    show what is different in two versions of a program
  --json       write the result as JSON, for other programs
  --help       show the help
  --version    show the version
```

In JSON, a function that is asked for by number is a number, and unusual bytes in names are written as `\x1b`. Damaged lists are empty there, and `problems` says why.

`#7` in a list is a function that is asked for by number, not by name. Exit codes: `0` fine, `1` the file cannot be read, `2` wrong options.

## Build from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 24 and what [Tauri needs](https://tauri.app/start/prerequisites/) on your system. On Windows:

| Command in the main folder | What it does |
|---|---|
| `run` | Builds the app and opens it |
| `run dev` | Opens the app and updates it while you change the code |
| `run test` | Runs all tests and checks |
| `run package` | Makes the installer and the zip file in `target\package` |
| `run release` | Runs all tests, then publishes the next version. For maintainers |
| `cargo build --release` | Builds only the command line tool. This needs only Rust |

In PowerShell, write `.\run` instead of `run`. On macOS and Linux, use these commands in `app/`: `npm ci`, then `npx tauri dev` to try the app or `node scripts/package.mjs` to make the files for your system.

### Rust library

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

## Speed

A file is analysed once, in O(n) steps for n bytes plus sorting. After that, each question about an address is a binary search, O(log n). Measured on one computer:

| File | Functions | Time |
|---|---|---|
| 13 MB | 42,000 | 0.1 s |
| 383 MB | 1,700,000 | 4 s |

## Limits

- **The debugger works only on Windows,** for programs for Windows with code for Intel and AMD. A library needs the program that uses it. A program can find out that it is debugged, also if this is hidden.
- **No unpacking or decrypting.** For a packed program you see only what the packer left visible. The signs name the packer if it is a common one.
- **Code for Intel, AMD and 64-bit ARM only,** not for 32-bit ARM or .NET. For ARM programs there is no emulator yet, and functions of Microsoft's libraries are not recognised.
- **Programs for Linux:** those in Go have no names, and `main` is not found in every one. In 32-bit ones, texts are often not connected to the code that uses them.
- **Some functions can be missing:** those that a program looks up while running, and some in 32-bit programs.
- **Translations can have mistakes.** They have not been checked by native speakers yet. Corrections are welcome: the texts are in `app/src/languages/`.
- **The signer is not proven.** Odin Eye sees a changed file or a signature that was simply copied, but not a skilled forgery. Windows checks it fully under **Properties > Digital Signatures**.
- **Signs are not proof.** A file without signs can still be harmful.

## Legal use

Odin Eye is made for lawful work: studying malware to protect against it, checking programs before you run them, finding errors in your own software, and learning.

- Use it on programs that are yours, that you have permission to examine, or where the law allows it. The rules for reverse engineering differ between countries, and the licence of a program can limit it too.
- Do not use it to break copy protection, to steal code, to cheat in online games, or to harm other people or their computers.
- You are responsible for how you use it. It comes without any warranty, as the [licence](LICENSE) says. This section is not legal advice.

## Contributing

Report a problem or suggest an idea under [Issues](https://github.com/s-borlenghi/odin-eye/issues). Please never attach malware or private files. How the code works is in [docs/how-it-works.md](docs/how-it-works.md), its rules are in [AGENTS.md](AGENTS.md), the plans in [docs/state.md](docs/state.md), and the decisions in [docs/decisions.md](docs/decisions.md).

## Author

**Salvatore Borlenghi**, software developer and project analyst: [s-borlenghi.github.io](https://s-borlenghi.github.io/)

## Licence

[MIT](LICENSE)
