# Design

## Context

`util.rs`: `die` at `:15`, `or_warn` at `:25`; `die` is called at `:237`
(`HOME is not set`, in `home()`), `:287`, `:296`, `:300` (the helpers
that put an embedded program into a memory file). `home()` is called
from most modules and from the unit tests' `scratch`.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- No function named `die`; no `process::exit` in the library crates.
- A lint that keeps it so.

**Non-Goals:**
- `libc::_exit` in forked children (design-typed-errors D5).
- `util::warn` and `util::absent_ok`, which stay.

## Approach

`home()` returns `Result<PathBuf, UtilError>` with `NoHome`; `run()`
resolves it once at its start and passes the path down, so the modules
that call `home()` today take a `&Path`. The memory-file helpers return
`UtilError::Memfd { label, source }`. `RunError` takes `UtilError` with
`#[from]`.

`clippy.toml` gains `std::process::exit` under `disallowed-methods`; the
three `main.rs` files allow it on their `main`.

## Risks / Trade-offs

- [Passing the home path down touches many signatures] → mechanical; the
  compiler finds each.
- [A module was missed and still calls `die`] → the removal does not
  compile until none does.
