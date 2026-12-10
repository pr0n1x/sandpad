# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 1: the edge every later child returns into.
`sandpad::run()` returns nothing and ends the process from inside — two
exits for a usage error, two at the end of a run, and 12 `die` calls of
its own in `lib.rs`. While it does, no module below it has a caller to
return an error to. A `die` anywhere after the run's `Cleanup` and
`Terminal` guards exist also skips them: the process exits with the box's
layers mounted and the terminal's foreground group not handed back.

## What Changes

- `run()` returns `Result<ExitCode, RunError>`; `main` prints a failure
  as `sandpad: <chain>` on one line and exits with its status.
- `RunError` (thiserror): the failures of `lib.rs` itself, and
  `CliError` taken with `#[from]`.
- `cli::CliError` is derived with thiserror; its variants, `conflict()`
  and what clap prints stay. `sandpad-ui` follows the derive.
- The 12 `die` calls of `lib.rs` become returned errors; the run's
  guards are dropped on every return path.
- New dependencies: `thiserror` in the library, `eyre` in the binary.
  `clippy::disallowed_methods` forbids eyre's `context` and
  `with_context`.
- `ARCHITECTURE.md`: "Life of a run" and the failure section name `main`
  as the place a run ends.

## Capabilities

### New Capabilities

### Modified Capabilities
- `failure-reporting`: a run that fails after it set something up undoes it before it exits — the box's layers are released, its own files removed, the terminal handed back.

## Impact

`crates/sandpad/src/lib.rs`, `main.rs`, `cli.rs`; `crates/sandpad/Cargo.toml`; `crates/ui` where it names `CliError`; a `clippy.toml` at the workspace root.
