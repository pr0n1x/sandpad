# Proposal

## Why

Child of [design-typed-errors](../archive/2026-12-10-design-typed-errors/), wave 2, in a crate of its own. `sandpad-ui` builds
each failure as a `String` at the point it happens — in `desktop`, `run`,
`icon` and the editor — and shows it in a notification. Nothing can tell
a name clash from a write failure, and four early exits in `main` print
usage mistakes.

## What Changes

- A thiserror enum in each module that fails: `DesktopError`,
  `RunError` (the editor's, of a test launch), `IconError`; the editor's
  `badge_request` and `write_draft` return a `SaveError` that holds the
  draft's own checks and takes the other two with `#[from]`.
- Notifications show the error and its causes on one line, as `main`
  does elsewhere.
- `main`'s argument mistakes become one `UsageError` printed in `main`;
  `--help` is a value `parse_args` returns.
- `ARCHITECTURE.md`, "sandpad-ui": where a failure is shown.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/ui/src/desktop.rs`, `run.rs`, `icon.rs`, `editor.rs`, `main.rs`,
`theme.rs` (an error binding), and `thiserror` in `crates/ui/Cargo.toml`.
Not published; no other crate depends on it.
