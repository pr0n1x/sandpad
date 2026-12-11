# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 4. `net` runs the sandbox when `-n` or a helper
needs to act between `bwrap` starting and the app starting. It calls
`die` nine times; four of them first kill the processes it started
(`kill_all`), by hand, because nothing unwinds. `uevent` and `tty` sit on
the same path.

## What Changes

- `NetError` (thiserror) in `net.rs`; `net::run`, the pipe setup and
  `net::configure` return it, and `unroot` with them, `RunError` takes it with `#[from]`.
- A guard owns the processes `net::run` started — bwrap, the sandbox's
  init, the udev relay — and kills them when an error leaves the
  function, in place of the four `kill_all` calls and the relay's own.
- The `--snap` limit, added as a `die` by ban-discarded-results, is a
  variant.
- The three `or_warn` calls are written out in place.
- `uevent` and `tty`: their `io::Result` functions stay; the callers that
  warn keep warning.
- `ARCHITECTURE.md`, "Network (`-n`)": what a failed setup stops.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/net.rs`, `unroot.rs`, `uevent.rs`, `tty.rs`, and the call sites in `lib.rs`.
