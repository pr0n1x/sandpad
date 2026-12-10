# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 5, the last. Once the six children before it
have landed, `util::die` has callers only in `util.rs` itself, and
`util::or_warn` none. While they exist, the next change can call them.

## What Changes

- `util::die` and `util::or_warn` are removed.
- The five `die` calls inside `util.rs` become returned errors:
  `home()`, the memory-file helpers.
- `clippy::disallowed_methods` forbids `std::process::exit` outside the
  binaries' `main.rs`.
- PLAN.md: the phase table is empty again.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/util.rs` and the callers of `home()` and the memory-file helpers across the launcher; `clippy.toml`.
