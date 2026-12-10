# Design

## Context

`Result<_, String>`: `desktop::target_for` (`desktop.rs:300`) and the
write beside it, `run::start` (`run.rs:47`), `Started::poll` (`:73`),
`outcome` (`:126`), `icon::badge` (`icon.rs:97`),
`Draft::badge_request` (`editor.rs:642`), `write_draft` (`main.rs:311`).
`main.rs` exits at `:93` (after `--help`), `:105`, `:115`, `:121` (bad
`--size`, bad `--theme`, unknown option). `sandpad::cli::CliError` reaches
the editor through `cli::parse`.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- Typed errors from every function that returns a `String` error today.
- The texts a notification shows stay.

**Non-Goals:**
- The gpui event code, where a closed window is the only failure.
- A clap parser for the editor's three options.

## Approach

`DesktopError`: `Exists { path }` (a launcher of that name that is not
the one being edited), `CreateDir { path, source }`,
`Write { path, source, left: Option<PathBuf> }`, `Remove { path, source }`.
`RunError`: `Spawn { source }`, `Log { source }`,
`Failed { status, said }`. `IconError`: `Read { path, source }`,
`Render { reason }`, `Write { path, source }`. `SaveError` takes each
with `#[from]`: it adds nothing to them.

A helper turns any error into the one-line chain for a notification.

`main` parses its arguments in a function returning
`Result<Options, UsageError>` and prints `sandpad-ui: {error}` with
status 2; `--help` returns an option, not an exit.

## Risks / Trade-offs

- [A notification's text changes] → the unit tests of `desktop` assert
  on the clash and the write.
- [The name `RunError` exists in the launcher library too] → the two
  never meet in one scope; the editor's is `run::RunError`.
