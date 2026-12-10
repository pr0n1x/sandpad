# sandpad — implementation plan

What gets built, in what order, and what is left. What the project is and
how its parts fit is [ARCHITECTURE.md](./ARCHITECTURE.md); its behaviour is
specified under `openspec/specs/`. A phase is one OpenSpec change; phases of
one wave run in parallel. A phase that is finished is cut from this file.

## Phases

Failures returned as typed errors, with `main` the only place that ends a
run (ARCHITECTURE.md, "How a run fails"). `run()` and `main` have that
shape; until its phase is done a module below them ends the process
itself, through `util::die`.

| wave | change | builds | needs |
|---|---|---|---|
| 2 | `type-box-errors` | `BoxError`; `boxdir` and `owned` return it | — |
| 2 | `type-askroot-errors` | `AskError`; the askroot library, its binaries, the launcher's `askroot` module | — |
| 2 | `type-ui-errors` | the editor's error enums in place of `String` | — |
| 3 | `type-join-errors` | `JoinError`; `join` returns it | `type-box-errors` |
| 4 | `type-net-errors` | `NetError`; `net`, `unroot`, `uevent`, `tty` return it; the guard over the processes it started | `type-join-errors` |
| 5 | `retire-die` | `util::die` and `util::or_warn` removed; `process::exit` forbidden outside `main` | all of the above |
