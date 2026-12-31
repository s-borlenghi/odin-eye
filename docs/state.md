# State

At most one page. `/check` keeps it up to date.

## Now
Goal: publish version 0.1.0 on GitHub.

| Step | Who | State |
|---|---|---|
| Header, sections and imports of 32-bit and 64-bit programs | Claude | done |
| Read and understand the code, starting with `src/pe/imports.rs` | engineer | next |
| First commit, pushed to GitHub | Claude, when asked | done |
| See that the tests run on GitHub | engineer | open |
| Tag `v0.1.0` and check the program under "Releases" | engineer | open |

## Checked on 2026-12-31
- The imports of 8 real files were the same as those of Microsoft's `dumpbin`.
- Of 1,200 files from Windows, 1,197 were read and none crashed the tool. 3 were refused; the one looked at is a 16-bit program.

## Ideas, not decided
Exported functions, delay-loaded functions, readable texts in a file, output as JSON, other formats such as ELF.

## Known problems
- The two workflows in `.github/workflows` have not run yet.
