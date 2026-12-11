# Design

## Context

`askroot::helper_binary` looks beside the running executable first, then
in the libexec directories, then on `PATH`. In a test that is
`target/debug`, where `cargo build` puts the workspace's binaries and
`cargo test` puts only those of the package under test that has
integration tests: `sandpad`, not `sandpad-askroot-shim` or
`sandpad-askroot-dialog`. The tests that need the helper are the `-p
root` ones and the PTY ones in `crates/sandpad/tests/sandpad.rs`; most
replace the dialog through `SANDPAD_ASKROOT_DIALOG` but all run the real
shim.

## Goals / Non-Goals

- A test run never executes a helper older than its source, whether it
  is started by `just t`, `just p` or a bare `cargo test`.
- Not a goal: changing where an installed sandpad finds its helpers.

## Approaches, to be decided when the change is taken into work

1. **The test recipe builds first**: `just test` runs `cargo build -p
   sandpad-askroot --bins` before `cargo t`. One line; a bare `cargo
   test` is still exposed.
2. **An integration test in `sandpad-askroot`**: with one, cargo builds
   that package's binaries on every workspace `cargo test`. Covers the
   bare command when the whole workspace is tested, not `cargo test -p
   sandpad`.
3. **The tests build what they run**: a once-per-run step in
   `tests/sandpad.rs` that runs `cargo build -p sandpad-askroot --bins`
   (cargo's own lock makes it safe beside a running `cargo test`) before
   the first test that needs a helper. Covers every way of starting the
   tests; costs a cargo invocation per test run.
4. **An artifact dependency** of `sandpad` on the helper binaries —
   unstable cargo (`-Z bindeps`), ruled out while the workspace builds on
   stable.

Taken: 3, alone (D2). The step is `build_helpers`, called from
`Scratch::new`.

## The timeout

After the helpers are built by the run: the suite through `just p`,
repeatedly, with `Pty::until` reporting its caller (`#[track_caller]`) and
the scratch directory of a failed test kept and read before anything is
removed. If it does not come back in a number of runs agreed with the
user, that is recorded and the matter closed.

It did not come back in 35 runs (D3).

## Risks / Trade-offs

- Approach 3 makes the test binary call cargo: it needs `CARGO` (set by
  cargo for tests) and a directory of the workspace to run in
  (`CARGO_MANIFEST_DIR`).
