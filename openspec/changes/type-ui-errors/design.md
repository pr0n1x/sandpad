# Design

## Context

`Result<_, String>`: `desktop::target_for` and `write_entry`,
`run::start`, `Started::poll`, `icon::badge`, `Draft::badge_request`
(`editor.rs`) and `SandpadUi::write_draft` (`main.rs`). `parse_args` in
`main.rs` ends the process after `--help` and for a bad `--size`, a bad
`--theme` and an unknown option. `sandpad::cli::CliError` reaches the
editor through `cli::parse`, whose failure only means "not a sandpad
line".

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- Typed errors from every function that returns a `String` error today.
- The texts a notification shows stay, but for one that named nothing
  (D5).
- Nothing outside `main` ends the process.

**Non-Goals:**
- The gpui event code, where a closed window is the only failure.
- A clap parser for the editor's three options.
- Showing the editor's warnings in its window.

## Approach

`DesktopError` (D4): `BadId { id }`, `Exists { path }` (a launcher of
that name that is not the one being edited), `CreateDir { path, source }`,
`Write { path, source }`, `WriteLeft { path, temporary, left, source }`
(the temporary file could not be removed either), `Remove { path, source }`.

`RunError`, of a test launch (D5): `NoCommand`, `Log { source }`,
`NotInPath { program }`, `Spawn { program, source }`, `Lost { source }`,
`Failed { status, said }`.

`IconError` (D3): `Run { source }` (`sandpad-icon.sh` cannot be run),
`Failed { said }` (its last line on stderr).

`SaveError` (D6), in `editor.rs`: the draft's own checks — `NoName`,
`NoCommand`, `NoBaseIcon { base }`, `BadIconName { name }`, `OwnFlag` —
and `Desktop`, `Icon`, each with `#[from]` and `#[error(transparent)]`:
it adds nothing to them.

Every variant that states a fact is built in the open (`Err(..)`,
`ok_or`, `map_err(|source| ..)`).

A notification shows `one_line(&error)` (D2): the error and each
`source()` below it, joined with `: `, as eyre's `{:#}` prints a chain.
The editor depends on `thiserror` only.

`parse_args` takes the arguments and returns
`Result<Option<Start>, UsageError>`, `None` for `--help` (D7).
`UsageError`: `Size { value }`, `Theme { value }`, `Unknown { option }`
(its text ends with the usage). `main` returns `ExitCode`: it prints the
usage and returns 0, or prints `sandpad-ui: {error}` and returns 2.

## Risks / Trade-offs

- [A notification's text changes] → unit tests beside the code assert on
  what the user reads: the clash, a bad id and a failed write in
  `desktop`, a failed launch in `run`, a failed badge in `icon`, the
  usage mistakes in `main`.
- [The name `RunError` exists in the launcher library too] → the two
  never meet in one scope; the editor's is `run::RunError`.
