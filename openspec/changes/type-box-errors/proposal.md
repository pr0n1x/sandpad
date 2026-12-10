# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 2, after `return-errors-from-run`. The modules
that prepare a box — `boxdir` and `owned` — call `die` 10 times.
Eight of those are in `boxdir`, where the `LayerLock` a failed setup
holds is then never dropped: the process exits and leaves the layers it
mounted.

## What Changes

- `BoxError` (thiserror) in `boxdir.rs`; `boxdir` and `owned` return it,
  `RunError` takes it with `#[from]`.
- The seven `or_warn` calls of `boxdir` are written as `if let Err(error) = … { warn(…) }` where the run goes on
  (design-typed-errors D4).
- Error bindings in the two modules are named `error`.
- `ARCHITECTURE.md`, "The box and its system layers": what a failed
  setup leaves.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/boxdir.rs`, `owned.rs`, and their call sites in `lib.rs`. No behaviour a user sees changes except that a failed setup releases the layers, which `return-errors-from-run` specifies.
