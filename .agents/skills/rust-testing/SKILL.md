---
name: rust-testing
description: Where tests live in this workspace and what they must and must not do - unit tests beside the code, behaviour through the binary in crates/sandpad/tests, scratch directories under ~/tmp/sandpad-tests, bounded waits, no dropped results. Use before adding, moving or changing a test, or deciding what is worth one.
---

# Tests

## Where a test lives

- **With the code it tests.** A unit test sits in a `#[cfg(test)] mod
  tests` beside the function. Test a crate's public behaviour in its own
  `tests/` directory, even when another crate has useful fixtures.
  `crates/sandpad/tests/sandpad.rs` runs the built launcher.
- **Behaviour a user observes is tested from outside**: run `sandpad` with
  real options, assert on its exit status, its stdout and stderr, and what
  it left in the box. Each scenario of a requirement in `openspec/specs/`
  is a candidate for one such test.
- **The integration tests build the helper binaries they run**
  (`build_helpers`, from `Scratch::new`): `cargo test` builds `sandpad`
  only, and sandpad runs the root helper's shim and dialog from beside
  itself. A test that does not go through `Scratch` and needs them calls
  it.

## What does not get a test

- **What a dependency already guarantees.** That clap parses a flag it
  was declared with; that the kernel keeps a file lock.
- **A copy of shipped code.** Never retype a shipped parser, table or
  constant into a test and assert on the copy. Call the shipped code, or
  don't write the test.
- A test that restates the implementation line by line. Assert on what
  the caller or the user sees.

## Files a test writes

- **Under `~/tmp/sandpad-tests/<name>-<pid>/`, never `/tmp`**: the tests
  need a real filesystem with user xattrs, and `/tmp` is small. The unit
  tests take the directory from `util::scratch`; the integration tests
  from their `Scratch`.
- A test removes what it created. A removal that fails fails the test,
  except in a `Drop`, which prints: a sandbox still unwinding must not
  turn a passed test into a failed one, and a panic while unwinding
  aborts the test binary.
- A test that starts a sandbox ends it, and leaves no mount and no
  `fuse-overlayfs` process behind.

## Waits

These hold for a test you write or change:

- **Every wait is bounded** by a named constant: a child that never exits
  must fail the test, not hang the run.
- **Never sleep to synchronise.** Wait for the event — a line of output,
  a file appearing, a process exiting — in a loop with a deadline.

## Async tests

- Bound receives, connects and joins with `tokio::time::timeout` and a
  named duration. Stop the workers the test starts and check their results.
- For timer logic, use paused time and `tokio::time::advance` when Tokio's
  `test-util` feature is enabled.
- Bind TCP listeners to `127.0.0.1:0` and read back the assigned address.

## In a test

Document non-trivial helpers, including private ones, with a short `///`
description of the scenario, evidence returned and any waiting or cleanup
guarantees (`rust-code-style`).

`unwrap`, and `expect` with a message that says what was expected, are
the normal way to fail. **`let _ =` is not written in tests either**: a
value that is deliberately not used goes through a helper that says why.
The rest of the code rules hold — named constants, no comments about
what the code used to be.
