# Tasks

## 1. The box modules

- [x] 1.1 Add `BoxError` to `boxdir.rs` and return it from `resolve`, `reset_system`, `LayerLock::acquire` and `mount_layer`, locking before the `LayerLock` exists (D4); verify no `die` is left in `boxdir.rs`
- [x] 1.2 Return `BoxError` from `owned::args`; verify no `die` is left in `owned.rs`
- [x] 1.3 Take `BoxError` into `RunError` with `#[from]` and propagate it from `run()` with `?`; verify clippy is clean
- [x] 1.4 Write the seven `or_warn` calls of `boxdir` as `if let Err(error)` with `warn`, and name the error bindings of both modules `error`; verify by grep
- [x] 1.5 Add an integration test of a box whose home cannot be created: the one-line message with its cause, status 1; verify it passes
- [x] 1.6 Say in ARCHITECTURE.md ("The box and its system layers", "How a run fails") what a failed setup returns and leaves, and move `unroot` to the net phase in PLAN.md; verify the text matches the code

## 2. Verification

- [x] 2.1 `just p` green

## Workflow follow-up

- Archive the change after the user's review; cut its phase from PLAN.md in the same commit.
