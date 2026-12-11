# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 5, the last. Once the six children before it
have landed, `util::die` has callers only in `util.rs` itself, and
`util::or_warn` none. While they exist, the next change can call them.

## What Changes

- `util::die` and `util::or_warn` are removed.
- The four `die` calls inside `util.rs` become returned errors:
  `home()` and the memory-file helper.
- `clippy::disallowed_methods` forbids `std::process::exit` in the whole
  workspace: every `main` returns an `ExitCode`.
- The last `or_warn` call, in `Cleanup::drop`, is written out.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/util.rs`; the callers of the memory-file helper in `boxdir.rs`, `owned.rs`, `tty.rs`, `join.rs`; `lib.rs`; `clippy.toml`; the `rust-errors` skill.
