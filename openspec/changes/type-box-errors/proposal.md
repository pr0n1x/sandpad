# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 2, after `return-errors-from-run`. The modules
that prepare a box — `boxdir`, `owned`, `unroot` — call `die` 11 times.
Eight of those are in `boxdir`, where the `LayerLock` a failed setup
holds is then never dropped: the process exits and leaves the layers it
mounted.

## What Changes

- `BoxError` (thiserror) in `boxdir.rs`; `boxdir`, `owned` and `unroot`
  return it, `RunError` takes it with `#[from]`.
- The seven `or_warn` calls of `boxdir` and the one of `unroot` are
  written as `if let Err(error) = … { warn(…) }` where the run goes on
  (design-typed-errors D4).
- Error bindings in the three modules are named `error`.
- `ARCHITECTURE.md`, "The box and its system layers": what a failed
  setup leaves.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/boxdir.rs`, `owned.rs`, `unroot.rs`, and their call sites in `lib.rs`. No behaviour a user sees changes except that a failed setup releases the layers, which `return-errors-from-run` specifies.
