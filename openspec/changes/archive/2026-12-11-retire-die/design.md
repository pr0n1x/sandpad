# Design

## Context

`util.rs` defines `die` and `or_warn`. After the six changes before this
one, `die` is called only there: in `home()` (`HOME is not set`) and
three times in `memfd_bind_args`, which puts an embedded program into a
memory file. `home()` is called once, at the start of `run()`, and from
the unit tests' `scratch`; `memfd_bind_args` from `owned::args`,
`boxdir::rootshim_args`, `tty::ttyexec_args` and `join::keeper_args`.
`or_warn` has one caller left, `Cleanup::drop` in `lib.rs`.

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

`UtilError` in `util.rs`: `NoHome`, and the three steps of the memory
file with the texts `die` printed — `Memfd { source }`, `Dup { source }`,
`WriteMemory { label, source }` (D2). `home()` returns `Result<PathBuf,
UtilError>`; `run()` already resolves it once and passes the path down.
`memfd_bind_args` returns `Result<_, UtilError>`, and each of its four
callers passes it on in its module's error, which takes it with a
transparent `#[from]`: `BoxError::Memory` (`boxdir`, `owned`),
`JoinError::Memory`; `tty`, which has no error of its own, returns
`UtilError` itself (D3). `RunError` takes `UtilError` with `#[from]`.

`clippy.toml` gains `std::process::exit` under `disallowed-methods`. No
`main` needs an exemption: all four return an `ExitCode` (D4).

## Risks / Trade-offs

- [A module was missed and still calls `die`] → the removal does not
  compile until none does.
