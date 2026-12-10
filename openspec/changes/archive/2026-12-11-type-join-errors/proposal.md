# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 3. `join` — the registry of running sandboxes
and the entry into one — calls `die` 13 times and writes its own
`eprintln` lines in four places. It is the module with the most forked
children, and the one whose failures a second run of the same launcher
sees.

## What Changes

- `JoinError` (thiserror) in `join.rs`; the registry and `join::run`
  return it, `RunError` takes it with `#[from]`.
- `enter` returns an `EnterError` naming the system call, in place of
  `String`; `share` says `GoingDown` in place of `()`.
- The three `or_warn` calls are written out in place.
- The four forked-child exits stay (design-typed-errors D5); their
  parents map what they read to variants.
- `ARCHITECTURE.md`, "Joining a running sandbox": how a failed join is
  reported.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/join.rs` and its call sites in `lib.rs`.
