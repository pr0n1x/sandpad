# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 2, in a crate of its own. The `sandpad-askroot`
library returns `Result<_, String>` from its parsers and its dialog and
`io::Result` from its socket code; its two binaries and the launcher's
`askroot` module each decide what to print. The launcher's module also
calls `die` twice.

## What Changes

- `AskError` (thiserror) in the library, for the socket protocol and the
  dialog; `ParseError` for the three command-line parsers, whose texts
  the shim prints to the app that called `sudo`. A `Runner` returns a
  boxed error in place of a `String`.
- The shim and the dialog get a `main` that reports through eyre with
  their own prefixes.
- The launcher's `askroot` module returns a `RootError`, which wraps
  `AskError`, in place of its two `die` calls; `RunError` takes it with
  `#[from]`. Its forked-child exits stay.
- `ARCHITECTURE.md`, "Root on request (`-p root`)": how a refused or
  failed request reaches the app.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/askroot` (library and both binaries), `crates/sandpad/src/askroot.rs` and its call sites in `lib.rs`. `sandpad-askroot` is published on crates.io: its public functions change their error types, a breaking change for its next release (design, D9).
