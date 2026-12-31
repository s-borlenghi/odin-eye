# odin-eye

Looks inside Windows program files (`.exe`, `.dll`, `.sys`) and shows what they are, how they are built and which functions they ask other libraries for.

It is small, fast and has no dependencies. It only reads files: **nothing in them is ever run**.

```text
> odin-eye C:\Windows\System32\notepad.exe
Header
  File size      360448 bytes
  Machine        x64, 64-bit
  PE header at   0xf8
  Image base     0x140000000
  Start address  0x19c0

Sections (8)
  name      address   in memory  in file   size      rights
  .text     00001000  000267e2   00001000  00027000  r-x
  .rdata    00029000  0000a6c8   00029000  0000b000  r--
  ...

Imports (50 libraries, 315 functions)
  GDI32.dll (25)
    SetMapMode
    SetViewportExtEx
    ...
```

## Use

```text
odin-eye [options] <file>

  --header     show only the header
  --sections   show only the sections
  --imports    show only the libraries and functions the program asks for
  --help       show the help
  --version    show the version
```

`#7` in the import list is a function that the program asks for by number, not by name.

Exit codes: `0` fine, `1` the file cannot be read, `2` wrong options.

## Build

Install [Rust](https://rustup.rs), then:

```text
cargo build --release
```

The program is then `target/release/odin-eye.exe`.

## Use it as a library

```rust
use odin_eye::pe::{Header, read_imports, read_sections};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("program.exe")?;
    let header = Header::read(&bytes)?;
    let sections = read_sections(&bytes, &header)?;

    for library in read_imports(&bytes, &header, &sections)? {
        println!("{}: {} functions", library.name, library.functions.len());
    }
    Ok(())
}
```

## What it does not do

- It is not a disassembler or decompiler. For reading code, use a tool such as [Ghidra](https://github.com/NationalSecurityAgency/ghidra). odin-eye gives the quick first look before that.
- It does not list delay-loaded functions, exported functions, or functions that a program looks up while running.
- It does not unpack or decrypt programs. For a packed program it shows only what the packer left visible.
- Old 16-bit programs are refused.

## Ideas for later

Exported and delay-loaded functions, readable texts in a file, output as JSON, other formats such as ELF.

## Working on it

The engineer decides and writes the core code; an AI assistant (Claude Code or GitHub Copilot) researches, prepares single steps and reviews. The rules are in [AGENTS.md](AGENTS.md), the next steps in [docs/state.md](docs/state.md), and the commands `/study`, `/design`, `/step` and `/check` in `.claude/skills`.

## Licence

MIT, see [LICENSE](LICENSE).
