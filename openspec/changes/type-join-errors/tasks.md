# Tasks

## 1. The join module

- [x] 1.1 Add `JoinError` and `EnterError` to `join.rs`; return them from `Registry::open`, `find`, `daemon`, `Daemon::into_watcher`, `enter`, `run` and `run_detached`; verify no `die` is left in `join.rs`
- [x] 1.2 Check the registry's `flock` (D4) and return a failed `waitpid` (D3); verify clippy is clean
- [x] 1.3 Take `JoinError` into `RunError` with `#[from]` and propagate it from `run()`; the join closure returns a result; verify clippy is clean
- [x] 1.4 Write the three `or_warn` calls as `if let Err(error)` with `warn`, name error bindings `error`, and give the detached status its constant; verify by grep
- [x] 1.5 Keep the four forked-child exits and print `EnterError`'s two fields in the root helper's child; verify no `?` lies between a `fork` and its child's `exec` or `_exit`
- [x] 1.6 Say in ARCHITECTURE.md ("Joining a running sandbox") how a failed join is reported; verify the text matches the code

## 2. Verification

- [x] 2.1 `just p` green, the `-z` mismatch tests included (D5)

## Workflow follow-up

- Archive the change after the user's review; cut its phase from PLAN.md in the same commit.
