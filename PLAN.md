# sandpad — implementation plan

What gets built, in what order, and what is left. What the project is and
how its parts fit is [ARCHITECTURE.md](./ARCHITECTURE.md); its behaviour is
specified under `openspec/specs/`. A phase is one OpenSpec change; phases of
one wave run in parallel. A phase that is finished is cut from this file.

## Phases

Failures returned as typed errors, with `main` the only place that ends a
run (ARCHITECTURE.md, "How a run fails"). `run()`, `main`, `boxdir`, `owned` and `join` have
that shape; until its phase is done a module below them ends the process
itself, through `util::die`.

| wave | change | builds | needs |
|---|---|---|---|
| 2 | `type-askroot-errors` | `AskError`; the askroot library, its binaries, the launcher's `askroot` module | — |
| 2 | `type-ui-errors` | the editor's error enums in place of `String` | — |
| 4 | `type-net-errors` | `NetError`; `net`, `unroot`, `uevent`, `tty` return it; the guard over the processes it started | — |
| 5 | `retire-die` | `util::die` and `util::or_warn` removed; `process::exit` forbidden outside `main` | all of the above |

Beside them, independent of the waves:

| change | builds | needs |
|---|---|---|
| `build-helpers-for-tests` | a test run builds the root helper's binaries it executes; the PTY timeout seen once on 2026-12-10 looked for again | — |
