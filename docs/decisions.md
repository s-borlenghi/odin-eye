# Decisions

Newest first. `/design` adds a line after each decision.

## Decided
| Date | Decision | Reason |
|---|---|---|
| 2026-12-31 | One set of files for Claude and Copilot: `AGENTS.md` and `.claude/skills` | Both read them, so nothing exists twice. `CLAUDE.md` only points to `AGENTS.md` |
| 2026-12-31 | A project of its own, as a library and a program | Useful for any Windows program, and other projects can use the library |
| 2026-12-31 | The general name `odin-eye`; the module is called `pe` | Other formats can come later as modules of their own |
| 2026-12-31 | No dependencies | The format is simple enough, and every line can be understood |

## Refused
| Date | Idea | Why not |
|---|---|---|
| 2026-12-31 | Present it as an alternative to Ghidra | It does not read code. It gives the first look before that |
