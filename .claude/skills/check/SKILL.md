---
name: check
description: Review the user's current changes for bugs and give the QA list. Updates the documentation once the QA passed.
argument-hint: "[files, or the error that was printed]"
disable-model-invocation: true
---
What to check: the text that the user typed after the command (empty: the uncommitted changes)

Do not change code, build or test. The user does the QA and commits.

1. Read the diff and the code around it. If an error was pasted, explain its cause first.
2. Look for: wrong behaviour, changed limits, defaults or order of fields, needless copies, lost error checks, forgotten users, tests and build files, leftovers of the old way.
3. Report only real problems, worst first: file and line, what goes wrong, the corrected code. Say plainly when there are none.
4. Give the QA list: command, expected result. Never call something tested that you did not see pass.
5. When the user reports that the QA passed:
   - Update `docs/state.md` (at most one page; remove what is done).
   - Correct `README.md` and other files in `docs/` where this change made them wrong or incomplete. Describe only what the code does now. Leave the rest alone.
   - List what you changed and suggest a commit message.
