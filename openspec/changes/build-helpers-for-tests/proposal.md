# Proposal

## Why

The integration tests of the root helper (`-p root`, the PTY tests) run
the `sandpad` cargo builds for them, and that `sandpad` runs the
`sandpad-askroot-shim` and `sandpad-askroot-dialog` it finds beside itself
in `target/debug`. `cargo test` does not build those two: they are
binaries of `sandpad-askroot`, which has no integration tests of its own,
so cargo has no reason to. What the tests run is whatever the last plain
`cargo build` left there.

On 2026-12-10 that was a shim built at 20:33, while the helper's sources
had changed at 21:34 (`dda92df`). Every test run of that evening — `just
p` of three changes, 97 runs of the integration suite — paired a current
launcher with a shim older than its source, and passed or failed against
code that was not the code in the tree. On a fresh checkout the helpers
are not there at all.

Seen once under that pairing, cause unknown:
`interactive_root_shell_returns_to_the_requesting_shell` gave up after its
15 seconds waiting for `PTY_PROMPT> `, the terminal showing only `$ ` — an
unprivileged shell without the test's `PS1`. Once in 57 runs of the suite
with type-join-errors in the tree, in a full `just p`; never in 40 runs on
the commit before it. Which of the test's six waits it was is not known,
and its scratch directory was not kept.

## What Changes

- A test run builds the helper binaries it executes: the tests of the
  launcher can no longer run a shim or a dialog that does not match the
  source.
- The timeout above is looked for again once they do, and what is found
  is recorded here: fixed if it has a cause in the code, captured as a
  change of its own if it needs one.
- `Pty::until` says which wait gave up (the caller's line), so the next
  such failure names its place.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`justfile` or `crates/sandpad/build.rs`/`Cargo.toml` (see the design),
`crates/sandpad/tests/sandpad.rs`. No change to what sandpad does.
