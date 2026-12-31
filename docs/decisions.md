# Decisions

Newest first. `/design` adds a line after each decision.

## Decided
| Date | Decision | Reason |
|---|---|---|
| 2026-12-31 | The app has six languages, with a small translation of our own: the English text is the key. The library and the command line stay in English | A few lines are enough, so no dependency is needed. The pages stay readable, and a missing text is shown in English |
| 2026-12-31 | The menu follows the order of the work: the file, look inside, help | The user asked for a more logical order. It is also the order of the lessons |
| 2026-12-31 | The app also runs on macOS and Linux. It still reads only Windows programs | The engineer wants it, and the library never needed Windows. The key is kept in the password store of each system, by `keyring` |
| 2026-12-31 | `run release` finds the version number from the commit messages, and a person confirms it | The messages already say what kind of change it is. Not every push is worth a new version |
| 2026-12-31 | The API key stays in the Windows credential store, and there is no encryption of our own | Windows encrypts it for the user and keeps the secret for that. A secret inside our app could be read by everyone, because the source code is public |
| 2026-12-31 | A small decompiler of our own that writes Rust, by fixed rules | The engineer wants it without AI. It shows what it cannot translate, and a test runs random code before and after simplifying to check that both do the same |
| 2026-12-31 | An installer (NSIS) for one user, and a zip file, from `app/package.mjs` | No administrator rights are needed, and the same script runs here and on GitHub |
| 2026-12-31 | A guide inside the app, with and without AI | It should teach people, not only give answers |
| 2026-12-31 | A reverse engineering tool with a desktop app, no longer only a first look | The engineer wants a tool to study programs and malware. The library stays usable without the app |
| 2026-12-31 | Static only: files are never run, debugged or changed | Malware must not run on the user's computer. It also keeps the tool simple |
| 2026-12-31 | `iced-x86` in the library | Reading Intel machine code correctly is years of work. It is written in Rust and needs nothing else |
| 2026-12-31 | The app uses Tauri, React and TypeScript | The analysis stays in Rust, and the window uses the browser that Windows already has |
| 2026-12-31 | Also in the app: `anthropic`, `keyring`, `sha2`, `serde`, `tauri-plugin-dialog` | The official library for Claude, the Windows credential store, fingerprints, JSON, and the window to choose a file |
| 2026-12-31 | The AI only answers. It gets no tools, and the user sees the text before it is sent | Texts in malware can be written to mislead an AI |
| 2026-12-31 | If Claude refuses, another Claude model may answer (`fallbacks`) | Questions about malware are sometimes refused by mistake |
| 2026-12-31 | One set of files for Claude and Copilot: `AGENTS.md` and `.claude/skills` | Both read them, so nothing exists twice. Claude Code reads `AGENTS.md` by itself since version 2.1.277, so there is no `CLAUDE.md` |
| 2026-12-31 | A project of its own, as a library and a program | Useful for any Windows program, and other projects can use the library |
| 2026-12-31 | The general name `odin-eye`; the module is called `pe` | Other formats can come later as modules of their own |
| 2026-12-31 | No dependencies for reading the file format | It is simple enough, and every line can be understood |

## Refused
| Date | Idea | Why not |
|---|---|---|
| 2026-12-31 | Attach to running programs and change their memory | The malware would have to run |
| 2026-12-31 | Wrap Ghidra, use its code or attach to it | odin-eye stands on its own |
| 2026-12-31 | Say that it is better than Ghidra or x64dbg | It is not. It is faster to start and simpler, and does less |
