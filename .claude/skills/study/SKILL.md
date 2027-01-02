---
name: study
description: Explain one module or problem and list what is wrong with it, with proof. Read-only.
argument-hint: "<module, file or problem>"
disable-model-invocation: true
---
What to study: the text that the user typed after the command. If it is empty or covers several modules, ask for one.

Change nothing. Do not build, test or start the program.

1. Read `docs/state.md`, and from `docs/how-it-works.md` only the part that fits.
2. Search first, then read only the parts that matter. Start with what the module offers to others (`pub`) and who uses it.
3. Separate what you verified (file and line) from what you assume. For an assumption, name the check that would prove it.

Answer in at most one page:
- **What it does**, in a few plain sentences, and how the data flows.
- **Problems**, worst first: where, proof, effect.
- **Not known**, and how to find out.
- **Next:** the one topic you would take to `/design`.
