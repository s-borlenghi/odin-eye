---
name: design
description: Turn a problem or goal into one recommended design and small steps, and record the user's decision.
argument-hint: "<goal or problem>"
disable-model-invocation: true
---
The goal is the text that the user typed after the command. If it is empty, ask for it.

Do not change code. The user decides.

1. Read `docs/state.md` and `docs/decisions.md`. Do not suggest again what was refused there, unless something changed; then say what.
2. Give one recommended design, and a second one only if it really differs. For each: idea, cost, risk, what it replaces.
3. Split it into steps. Each step has one purpose, builds and passes the tests alone, and names its files, its check, and who does it: **user** (new code, core logic) or **`/step do`** (moves, renames, module paths).
4. Ask for the decision and stop.

After the decision, and only then: add it to `docs/decisions.md` (date, decision, reason, what was refused) and write the steps into `docs/state.md`.
