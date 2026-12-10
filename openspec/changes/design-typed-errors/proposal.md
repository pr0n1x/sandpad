# Proposal

## Why

`sandpad` is a library since 0.3.0, and it ends the process itself: 44
calls of `die` and 14 direct exits across its modules, against 17
functions that return a `Result`. A failure is decided where it happens,
so no caller can add context, choose between stopping and going on, or
let cleanup run. The one error type in the workspace is `CliError`,
written by hand. [ban-discarded-results](../archive/2026-12-10-ban-discarded-results/)
removed the dropped results and left this shape in place: its `or_warn`
helper and its `die` for the `--snap` limit are the old style applied
once more.

## What Changes

This is a **design change**: it settles how errors are written in the
workspace and captures the changes that convert the code. It delivers no
code.

- The convention: a typed error enum per module boundary, derived with
  `thiserror`, returned to the caller; `eyre` in each
  binary's `main`, the only place that prints a failure and chooses the
  exit status. No `context` method anywhere.
- The convention's text: the skills `rust-errors`, `rust-code-style` and
  `rust-testing`, adapted to sandpad, under `.agents/skills/` with their
  Claude Code links; `AGENTS.md` gets the "Rust skills" table and the
  rules that hold with no skill loaded.
- The children it captures, each with its proposal and design:
  - `return-errors-from-run` — `run()` returns a result, `main` reports
    it; the edge every later child returns into.
  - `type-box-errors` — `boxdir`, `owned`, `unroot`.
  - `type-join-errors` — `join`.
  - `type-net-errors` — `net`, `uevent`, `tty`.
  - `type-askroot-errors` — the `sandpad-askroot` crate and the
    launcher's `askroot` module.
  - `type-ui-errors` — `sandpad-ui`.
  - `retire-die` — `util::die` and `util::or_warn` removed once nothing
    calls them.
- No relation spec and no interface definition: the exit statuses and the
  messages a user sees stay as they are.
- `ARCHITECTURE.md` gets a section on how a failure travels from a module
  to the exit status. `PLAN.md` gets the children's phases.

## Capabilities

### New Capabilities

### Modified Capabilities

## Impact

Every crate of the workspace, through the children. New dependencies:
`thiserror` in the three crates and `eyre` in their binaries; `sandpad` and
`sandpad-askroot` are published on crates.io. The public surface of the
`sandpad` library changes: `run()` returns a result and `cli::CliError`
becomes a thiserror enum, which `sandpad-ui` follows.
