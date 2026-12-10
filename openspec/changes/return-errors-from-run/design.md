# Design

## Context

`run()` is `crates/sandpad/src/lib.rs:29`, about 830 lines, and `main.rs`
is `fn main() { sandpad::run() }`. It exits at `lib.rs:35` and `:40`
(usage errors, with `CliError::exit_status_code()`), at `:703` (a run
that joined) and `:856` (a run that started a sandbox), and through
`die` at `:109`, `:197`, `:229`, `:379`, `:715`, `:729`, `:734`, `:744`,
`:756`, `:816`, `:825`, `:834`. The guards are `Cleanup` (`lib.rs:874`,
created at `:338`) and `tty::Terminal`; both exit paths drop them by hand
before `exit`, and `:737` forgets `Cleanup` in the parent of a daemon.
`:816` is the failure of an `exec` that replaces the launcher when it has
nothing to clean up.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- `run()` returns; `main` alone prints a failure and exits.
- The statuses and the texts of today (design-typed-errors D3).
- The guards run on every path out of `run()`.

**Non-Goals:**
- The `die` calls of the other modules: they keep ending the process until
  their own child converts them, so a failure below `lib.rs` still skips
  the guards after this change.
- The join closure's shape and the daemon's fork.

## Approach

**`RunError`** in `lib.rs`, one variant per failure of `run()` itself, each
with the text its `die` prints today: `NoX11Socket { path }`,
`AppNotFound { name }`, `NoSnap`, `NoRuntimeDir`, `Open { path, source }`,
`Fork { source }`, `SandboxNotStarted { said }`, `Open` again for
`/dev/null`, `Bwrap { source }`, `WaitBwrap { source }`, `DetachNothing` (`:715`:
`--detach` with no running sandbox to leave the app in), and
`Cli(#[from] CliError)`. `exit_status()` returns clap's status for `Cli`
and 1 for the rest, as an `ExitCode` (D2) (design-typed-errors D3). The variants of the later
children's enums are added by those children.

**`run()`** returns `Ok(ExitCode)` with the app's status where it calls
`exit(code)` today. The two hand-written `drop(terminal); drop(cleanup);`
pairs go: the guards are locals of `run()` and drop when it returns,
whichever way. The join closure returns its status in place of `-> !`.
The daemon parent keeps `mem::forget(cleanup)` — the daemon owns the
layers from there.

**`main`** is `fn main() -> ExitCode` (D2): `match sandpad::run()`. A
usage error prints through clap, which picks the stream; any other is
turned into an `eyre::Report` and printed `sandpad: {report:#}`. `main`
returns the error's status. `CliError::report()` goes: `main` is its one
caller's replacement.

**`CliError`** keeps its two variants and is derived:
`#[error(transparent)] Arguments(#[from] clap::Error)` and
`#[error("bind dir not found: {dir}")] BindNotFound { dir }`.

**The failed `exec`** at `:816` returns `RunError::Bwrap`: an `exec` that
returned has not replaced the process.

**The ban on `context`**: a `clippy.toml` with `disallowed-methods` for
`eyre::WrapErr::context` and `::with_context`.

**Binary size**: the release binary is 1,320,728 bytes with `thiserror`
and `eyre`, against 1,263,384 for 0.3.0 — 57,344 bytes more, 4.5%.

## Risks / Trade-offs

- [A message changes] → `usage_errors_and_help_through_the_binary` and
  the integration tests that read stderr.
- [The guards now run where `die` in `lib.rs` skipped them] → that is the
  requirement this change adds; for each of the 12 sites the tasks check
  what the guard does at that point (before `:338` there is none).
- [`run()`'s signature is public API of a crate on crates.io] → the
  release that carries it is a minor version, as 0.3.0 was for the
  library split.
