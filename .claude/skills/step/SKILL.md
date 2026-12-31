---
name: step
description: Give the code for the next single step so the user can write it. With "do", make one mechanical or documentation change in a named folder.
argument-hint: "[what] | do <mechanical change or docs> in <folder>"
disable-model-invocation: true
---
The request is the text that the user typed after the command (empty: the next open step in `docs/state.md`)

One step only. Read the exact places it touches before you answer, so that the code fits.

**Normal: the user writes.** Change no files. Give:
1. The goal in one sentence.
2. For each file: the place, and the code that is ready to type. Say why only where it is not obvious.
3. What else must change with it: users, tests, build files.
4. The check command and the expected result. Say that the code is not compiled yet.

**Starts with `do`: you write.** Allowed only for changes that keep the behaviour: moves, renames, include paths, formatting, and documentation (README, `docs/`, comments).
1. If the folder is missing, or the change needs a design choice, say so and stop.
2. Edit only the named folder, and the lines elsewhere that must follow a move or rename. List those.
3. Look at every target before you overwrite or delete it. Files with the same name can differ.
4. For documentation, read the code first and write only what it shows. Explain purpose and reasons, not what each line does. Mark what you could not verify.
5. Do not build, test or commit. Show `git diff --stat`, anything unusual, and the check command.
