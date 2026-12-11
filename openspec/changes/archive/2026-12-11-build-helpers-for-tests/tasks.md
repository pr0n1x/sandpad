# Tasks

## 1. The helpers

- [x] 1.1 Build the helper binaries from `tests/sandpad.rs` once per run, in the profile of the `sandpad` under test (D2); verify a deleted shim and a shim older than its source are both rebuilt by a test run
- [x] 1.2 Make `Pty::until` report its caller's line; verify clippy is clean

## 2. The timeout

- [x] 2.1 Run `just p` repeatedly with the helpers built by the tests and record what is found (D3)

## 3. Verification

- [x] 3.1 `just p` green

## Workflow follow-up

- Archive the change after the user's review; cut its row from PLAN.md in the same commit.
