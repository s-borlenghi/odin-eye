# Decisions

Newest first. `/design` adds a line after each decision.

## Decided
| Date | Decision | Reason |
|---|---|---|
| 2027-01-02 | The video (8 MB) and its moving preview (4 MB) are in the repository, not on a video site | GitHub plays no files of this size, so the link goes to jsDelivr, which delivers files of GitHub projects as they are. Change them rarely: every version stays in the history |
| 2027-01-02 | The size of the text changes the whole window, from 80 % to 200 %, and below 800 points of width everything stands below the code | One setting works for every page, and nothing overlaps or is cut off when somebody needs large letters |
| 2027-01-02 | On macOS and Linux the menu shows the debugger, but it cannot be chosen, and it says why | Who looks for it should learn that it is missing there, not think that the app is broken |
| 2027-01-02 | The debugger joins only programs that come from the open file. The start page lists the running programs, but choosing one only opens its file | So the page always shows the right code, and one wrong click changes nothing. A second question comes before joining |
| 2027-01-02 | The debugger may search the memory of a program, hold values and join a program that already runs. It asks first, and it does not hide from protections of games | The engineer wants one tool for what Ghidra, x64dbg and Cheat Engine do. This changes the refusal of 2026-12-31 |
| 2027-01-02 | The name of a structure counts in the whole program, and the calls carry it to other functions. Two structures with the same name are one. In a single function the user can say that it is not this one | Ghidra asks for the type in each function. Following the calls saves that work, and a wrong guess can be taken back where it is wrong |
| 2027-01-02 | The Rust view shows structures and lists (`rcx.field_10`, `rcx[rdx]`), only from what one function does with an address, and only without signs against it | A field is easier to read than a calculation. Looking only at one function keeps it fast, and a wrong guess still names the right address |
| 2027-01-02 | Numbers in structures have no sign (`u32`), and `as i32` stands where a sign counts | The instructions say it for each use, not for the field |
| 2027-01-02 | The type of a result is left out if it only comes from another call, or could be a decimal number | No type is better than a wrong one |
| 2027-01-02 | Japanese and Korean are new languages of the app, so there are eight | The engineer asked for them. Like the others, they need somebody who speaks them to read them once |
| 2027-01-02 | A right click shows what can be done with a line or row, and F1 lists all keys. Nothing can only be done there | Other tools work like this, so people try it. Who does not know it loses nothing |
| 2027-01-02 | The menu has a symbol for each page, drawn by us, and can be folded to a strip of symbols | The code gets more room, and no dependency is needed for a few lines |
| 2027-01-02 | The window shows less at once: pages that cannot be used are not in the menu, rare ones are behind "More", bytes beside the code are off, and harmless signs are folded. Nothing was removed | With each version there was more to see, and new users did not know where to look |
| 2027-01-02 | Emulator and debugger stay two pages, in one group of the menu with the words "safe" and "runs it" | They look alike, but only one of them runs the program. That must be clear before the click |
| 2027-01-02 | The tutorial leads through each step and points to the next place from the start, and it can show the answer. Hints are gone | Without experience, "open the function that decides" was too hard. Who wants to search alone can turn the pointer off |
| 2027-01-02 | The installer for Windows updates an older version after one question, in its own folder. The app does not look for new versions | Before, it asked whether to uninstall first, which sounds as if notes were lost. Looking for versions would need the internet, and the app sends nothing there |
| 2027-01-02 | The debugger is a package of its own, `debugger/`, that only the app uses | The library and the command line tool stay unable to run anything, and all `unsafe` code is in one place |
| 2027-01-02 | `windows-sys` in the debugger | The definitions of Windows, from Microsoft. It was in the app already, through Tauri. Writing them ourselves would only add mistakes |
| 2027-01-02 | The debugger starts programs, but does not join ones that run already | Starting covers nearly everything, and nobody can choose a wrong program by mistake. Can be added later |
| 2027-01-02 | A debugger is added. The user chooses for each file: only read it, which stays the normal way, or debug it, which runs it. It is our own, in Rust, first for Windows | The engineer wants a complete tool, as x64dbg and Ghidra are. Running is never a surprise: it needs a clear question for each file |
| 2027-01-02 | The Rust view leaves out how compilers guard the end of the stack (`__security_check_cookie`, `__stack_chk_fail`) | It says nothing about the program and hid the real result. The list still shows it |
| 2027-01-02 | The Rust view writes short blocks twice if that saves a label or a `match` | `return 0;` where it is decided is how people write code. The price is that a line of machine code can stand there twice |
| 2027-01-02 | Files are sorted into folders by what they are about, in the library and in the page. `src/pe` stays one folder | The folders had grown to 20 files. In `src/pe` each file is one list of the format, and the map of the format is the best order for them |
| 2027-01-02 | `yaxpeax-arm` and `yaxpeax-arch` in the library | Like for Intel code, reading every ARM instruction correctly is years of work. They are small, written in Rust, and their licence (0BSD) allows everything. They only give the text and the parts of an instruction; what it means is our own code |
| 2027-01-02 | The Rust view for ARM uses the same steps as for Intel, with its own translation (`arm.rs`) | Everything after the translation stays one piece of code, and both kinds of programs look the same |
| 2027-01-01 | Library functions are recognised by fingerprints that we make ourselves from the libraries of Microsoft's compiler (14.52) and the Windows SDK (10.0.26100). Only a number and a name for each function are in the project | Nobody else's list and licence is needed, and no code of Microsoft is given away. Other versions are only recognised where the code is the same |
| 2027-01-01 | The emulator does only harmless Windows functions itself (memory, texts, last error). For all others the user says the result | A wrong invented answer would mislead. The user can also try what happens if a function fails |
| 2027-01-01 | Memory in the emulator is stricter than on real Windows: one byte too far, or memory that was given back, is a mistake at once | This is how hidden mistakes are found |
| 2027-01-01 | Variables in the Rust view are named after the arguments of about 270 Windows functions, written down by us in `windows.txt`. The user's names are kept with the notes | Names say more than registers. A list of our own needs no dependency and no licence. Full types are left out for now: a wrong type misleads more than none |
| 2027-01-01 | An emulator will be added after the Rust view is readable: code from a file is then calculated on an invented processor, when the user asks. It never runs on the real one | The engineer wants to see real values, find the reason of a crash and go through a function step by step. This will replace "never run" in the rules when it is built |
| 2027-01-01 | 32-bit programs stay. Mistakes in them are fixed, but new work starts with 64-bit | Much malware and old software is 32-bit. Nearly all new programs are 64-bit |
| 2027-01-01 | The Rust view says when it left out a saved register that the function could still read | It happens in less than 1 of 100 functions. Leaving it out silently could mislead |
| 2027-01-02 | The tutorial has a program of its own, as a finished file in the repository with its source beside it. It is part of the app and never written to the disk | Every user has the same program with the same addresses, so the app can check each step, also on a Mac and on Linux. It was written for this and only asks for a number, so the rule about real programs is kept |
| 2027-01-02 | Programs for Linux (ELF) are read by a module of their own, `src/elf`. It gives the same `Contents` as `src/pe`, so the rest does not need to know the system, except for the rules of calls | It is the next step of the plan. This replaces "It still reads only Windows programs" |
| 2027-01-02 | `cpp_demangle` and `rustc-demangle` in the library | Linux files often have the names of C++ and Rust functions, in a form that nobody can read. The rules for it are long and easy to get wrong. Both are written in Rust and need little else |
| 2027-01-02 | A Linux program that can be anywhere in memory is shown at `0x100000000`, in 32-bit ones at `0x50000000` | The file says 0. Then addresses would look like small numbers, and a number in the code like the name of a function |
| 2027-01-02 | The command line shows damaged lists as empty, and says so under "Problems" | JSON already did this. Before, one damaged list hid all others |
| 2027-01-01 | Each step of the plan is tested, merged and published on its own | The engineer wants to see the history on GitHub |
| 2027-01-01 | Finished branches are deleted after the merge | The engineer wants fewer branches online. `main` has all their commits, and the tags mark the versions |
| 2027-01-01 | "Copy for an AI" in the code and the lists. There is no page for it, and the guide says nothing about it | The engineer wants to choose a part of the code or an import and paste it into an AI. The page writes the text itself, from what it already has |
| 2027-01-01 | The installer for Windows asks: for everybody (`Program Files`) or for one user (`AppData\Local\Programs`). Notes and settings are in `AppData\Local\Odin Eye`, on Linux in `~/.local/share/odin-eye`, on macOS as before | The engineer wants the usual places of each system. This replaces the installer for one user |
| 2027-01-01 | The Rust view explains the chosen line in simple words, by fixed rules and in all six languages | The engineer finds the Rust view hard to read. Fixed rules need no AI, send nothing, and always say the same about the same line |
| 2027-01-01 | A list with the number of arguments of about 4,000 Windows functions is part of the library | Without it, the arguments of calls are only a guess, and the stack of 32-bit programs cannot be followed. It has only names and numbers, and no dependency is needed |
| 2027-01-01 | Decimal numbers are compared exactly as the processor does it, even if that looks longer | After a comparison the processor also says "less" if one side is no number. Hiding that would be wrong |
| 2027-01-01 | `main` is looked for, and a place found between functions must look like code | The code of the author is what people look for first. Showing texts as functions is worse than missing a few |
| 2027-01-01 | The questions for an AI are removed from the app, and the guide has nothing about AI any more. The guide itself stays | The engineer wants it. It was removed by mistake for a short time. This replaces the decisions below about a guide with AI and about questions for an AI |
| 2027-01-01 | `sha2` in the library too | It shows whether a signature was made for another file. The app already had it. It is not enough to prove the signer |
| 2027-01-01 | The signer is shown, but the signature is not checked, and the app says so | A real check needs cryptography and the list of trusted companies of each system: new dependencies. Without the warning, a copied signature would look like a proof |
| 2027-01-01 | The command line writes JSON with a few functions of its own | It is little code, so no dependency is needed |
| 2027-01-01 | The warning about code in other programs needs a function that writes there and one that starts code there | Before, any two of ten functions were enough, also two that only share memory. Only writing is now "look closer" |
| 2027-01-01 | The app has no API and no key any more. It writes a question, and the user copies it into any AI | The engineer wants it. Most people have an AI with a login but no API key. It also means that the app sends nothing, and needs `anthropic` and `keyring` no longer. The fixed instructions are in the question, because that AI may have tools |
| 2026-12-31 | The app has six languages, with a small translation of our own: the English text is the key. The library and the command line stay in English | A few lines are enough, so no dependency is needed. The pages stay readable, and a missing text is shown in English |
| 2026-12-31 | The menu follows the order of the work: the file, look inside, help | The user asked for a more logical order. It is also the order of the lessons |
| 2026-12-31 | The app also runs on macOS and Linux. It still reads only Windows programs | The engineer wants it, and the library never needed Windows. |
| 2026-12-31 | `run release` finds the version number from the commit messages, and a person confirms it | The messages already say what kind of change it is. Not every push is worth a new version |
| 2026-12-31 | A small decompiler of our own that writes Rust, by fixed rules | The engineer wants it without AI. It shows what it cannot translate, and a test runs random code before and after simplifying to check that both do the same |
| 2026-12-31 | An installer (NSIS) for one user, and a zip file, from `app/scripts/package.mjs` | No administrator rights are needed, and the same script runs here and on GitHub |
| 2026-12-31 | A guide inside the app, with and without AI | It should teach people, not only give answers |
| 2026-12-31 | A reverse engineering tool with a desktop app, no longer only a first look | The engineer wants a tool to study programs and malware. The library stays usable without the app |
| 2026-12-31 | Static only: files are never run, debugged or changed. Since 2027-01-01 the emulator can calculate their code, on an invented processor. Since 2027-01-02 the debugger can run them, after a question | Malware must not run on the user's computer. It also keeps the tool simple |
| 2026-12-31 | `iced-x86` in the library | Reading Intel machine code correctly is years of work. It is written in Rust and needs nothing else |
| 2026-12-31 | The app uses Tauri, React and TypeScript | The analysis stays in Rust, and the window uses the browser that Windows already has |
| 2026-12-31 | Also in the app: `sha2`, `serde`, `tauri-plugin-dialog` | Fingerprints, JSON, and the window to choose a file |
| 2026-12-31 | The user sees the text for an AI before it leaves the app | Texts in malware can be written to mislead an AI |
| 2026-12-31 | One set of files for Claude and Copilot: `AGENTS.md` and `.claude/skills` | Both read them, so nothing exists twice. Claude Code reads `AGENTS.md` by itself since version 2.1.277, so there is no `CLAUDE.md` |
| 2026-12-31 | A project of its own, as a library and a program | Useful for any Windows program, and other projects can use the library |
| 2026-12-31 | The general name `odin-eye`; the module is called `pe` | Other formats can come later as modules of their own |
| 2026-12-31 | No dependencies for reading the file format | It is simple enough, and every line can be understood |

## Refused
| Date | Idea | Why not |
|---|---|---|
| 2027-01-01 | A sandbox of our own that runs programs | One mistake in it, and malware reaches the computer. An emulator is safer. A button for Windows Sandbox can be decided later |
| 2027-01-01 | Log in with a Claude plan (Free, Pro, Max) inside the app | Anthropic does not allow it in apps of other developers: <https://code.claude.com/docs/en/legal-and-compliance> |
| 2026-12-31 | Wrap Ghidra, use its code or attach to it | odin-eye stands on its own |
| 2026-12-31 | Say that it is better than Ghidra or x64dbg | It is not. It is faster to start and simpler, and does less |
