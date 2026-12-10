# Design

## Context

The launcher (`crates/sandpad`) is a library with one public function,
`run()`, and a three-line `main`. Its modules report through
`util::die` (message, exit) and `util::warn`; 17 of its functions return a
`Result`. `sandpad-askroot` returns `io::Result` and strings from its
library and prints in its two binaries. `sandpad-ui` passes failures as
`String` to its notifications. See proposal.md for why this changes.

## Goals / Non-Goals

**Goals:**
- One written convention for errors, and the code style around it, that an
  agent loads before writing Rust here (D15, D9).
- A captured, ordered set of changes that converts every crate (D14).
- No change in what a user sees (D3).

**Non-Goals:**
- Converting any code: the children do.
- `tracing` (D2), nightly rustfmt, edition 2024, constants for every
  literal (D9).
- An audit of results dropped by `.ok()`, `is_ok()` or `unwrap_or…`; a
  child fixes those in the functions it converts and no others.

## Approach

### The typed side

Each module boundary has one error enum, named for it and derived with
`thiserror` (D15): `CliError`, `BoxError` (`boxdir`, `owned`, `unroot`),
`JoinError`, `NetError` (`net`, `uevent`, `tty`), and in `sandpad-askroot`
`AskError`; in `sandpad-ui` one per module that fails (`desktop`, `run`,
`icon`). A variant is one way the operation fails and carries the facts
of it — a path, an interface name — and the wrapped error as `source`.
Its message says what this layer was doing and does not repeat the
source.

How a variant is built depends on what it carries (D15). One that
carries a fact of its own is built in the open; one that only passes a
lower error on takes it with `#[from]`:

```rust
#[derive(Debug, thiserror::Error)]
pub enum BoxError {
    #[error("cannot open {path}")]
    Open { path: PathBuf, source: io::Error },
    #[error("the box has no home directory")]
    NoHome,
    #[error("cannot set up the box's layers")]
    Layers(#[from] LayerError),
}

let file = fs::File::open(&path).map_err(|source| BoxError::Open { path, source })?;
let home = home_dir().ok_or(BoxError::NoHome)?;
mount_layers(&b)?;
```

A `#[from]` is removed, and its `?` becomes a `map_err`, when the variant
comes to need a fact the conversion cannot supply. No `context` method is
called anywhere.

A function that can fail returns its module's error. A function that
decides a failure does not stop the run says so in place, with
`if let Err(error) = … { warn(…) }` (D4).

### The edge

`sandpad::run()` returns `Result<ExitCode, RunError>`. `RunError` is the
library's top enum: a variant per module error, as `source`, plus the
failures of `run()` itself. It has `exit_status()`, which is where the
statuses of D3 live.

`main` is the only function that prints a failure and ends the process.
It turns the `RunError` into an `eyre::Report`, prints `sandpad: ` and the
chain on one line, joined with `: ` (`{report:#}`), and exits with the
error's status (D3). Where `main` adds text of its own it uses
`wrap_err`, never `context` (D15). The binaries of `sandpad-askroot` and
`sandpad-ui` follow the same shape with their own names.

A forked child reports over its pipe and calls `_exit`; the parent maps
what it reads to a variant (D5).

### The order

Per D14: the edge, then the module boundaries, then the helpers'
removal. While both styles coexist, a module not yet converted still
calls `die`.

| wave | change | builds |
|---|---|---|
| 1 | `return-errors-from-run` | `RunError`, `run()` returning it, `main` with eyre, `CliError` as a thiserror enum |
| 2 | `type-box-errors` | `BoxError`; `boxdir`, `owned`, `unroot` return it |
| 2 | `type-askroot-errors` | `AskError`; the askroot library, its binaries, the launcher's `askroot` module |
| 2 | `type-ui-errors` | the editor's error enums in place of `String` |
| 3 | `type-join-errors` | `JoinError`; `join` returns it |
| 4 | `type-net-errors` | `NetError`; `net`, `uevent`, `tty` return it |
| 5 | `retire-die` | `util::die` and `util::or_warn` removed |

### The convention's text

Three skills under `.agents/skills/`, linked from `.claude/skills/`,
adapted per D9, and in AGENTS.md the "Rust skills" table with the rules
that hold when no skill is loaded: typed errors in libraries, eyre in `main`, no `context` method, no exit outside `main`
and forked children, a prompt death on SIGINT/SIGTERM.

### Where each part is written

| section | home |
|---|---|
| The typed side | `.agents/skills/rust-errors`; each child's `design.md` for its enum |
| The edge | `return-errors-from-run/design.md`; `ARCHITECTURE.md`, a section on how a failure reaches the exit status |
| The order | `PLAN.md` |
| The convention's text | `.agents/skills/rust-errors`, `rust-code-style`, `rust-testing`; `AGENTS.md` |

## Risks / Trade-offs

- [A message or status changes by accident] → the integration tests
  assert on texts and statuses; each child runs them (D3).
- [Cleanup that today is skipped by `exit` starts to run when the error
  is returned] → each child's design lists the `Drop`s on its return
  paths and says what running them changes.
- [Two styles in the tree between wave 1 and wave 5] → each wave leaves
  `just p` green; PLAN.md names what is left.
- [A `#[from]` hides where a failure came from, since two call sites
  convert into one variant] → the variant gets its fact and a `map_err`
  when a message turns out not to say enough (D15).
- [eyre's `context` slips in at the edge] → `return-errors-from-run` adds
  `clippy::disallowed_methods` for `context` and `with_context`.
- [`thiserror` and `eyre` grow the binary and the build] → measured in
  `return-errors-from-run` against the 0.3.0 binary and stated in its
  design.
