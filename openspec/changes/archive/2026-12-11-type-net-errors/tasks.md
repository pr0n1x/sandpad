# Tasks

## 1. The net module

- [x] 1.1 Add `NetError` to `net.rs`; return it from `Pipe::new`, `Pipes::new`, `configure` and `run`, with `Pasta` and `PastaVia` (D3); verify no `die` is left in `net.rs`
- [x] 1.2 Add the `Started` guard over bwrap, the init and the udev relay, held until bwrap has been waited for (D2), and remove the hand-written `kill_all` calls; verify by the integration test of a failing pasta (D7) and by the `-n` tests running to completion
- [x] 1.3 Check the guard's `kill` and `waitpid` (D4); verify clippy is clean
- [x] 1.4 Return `NetError::Nsenter` from `unroot::map` and `map_or_warn`; verify no `die` is left in `unroot.rs`
- [x] 1.5 Take `NetError` into `RunError` with `#[from]` and propagate it from `run()`; verify clippy is clean
- [x] 1.6 Write the three `or_warn` calls as `if let Err(error)` with `warn`, name error bindings `error` in `net`, `uevent` and `tty`, and give bwrap's status timeout its constant; verify by grep
- [x] 1.7 Keep `uevent`'s and `tty`'s signatures (D5) and the relay's forked-child `_exit`; verify `askroot.rs` is unchanged
- [x] 1.8 Say in ARCHITECTURE.md ("Network (`-n`)", "How a run fails") what a failed setup stops and which modules return `NetError`; verify the text matches the code

## 2. Verification

- [x] 2.1 Add the integration test of a failing pasta and a unit test of an unknown interface (D7); verify both pass
- [x] 2.2 `just p` green

## Workflow follow-up

- Archive the change after the user's review; cut its phase from PLAN.md in the same commit.
