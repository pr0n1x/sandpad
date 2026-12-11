# Tasks

## 1. The library

- [x] 1.1 Add `AskError` and `ParseError` to `sandpad-askroot`; return them from the parsers, `Reply::decode`, `request`, `Server::bind`, `receive` and `ask` (D4); verify no `Result<_, String>` is left in `crates/askroot`
- [x] 1.2 Give `Runner` a boxed error and write a reply's error as its chain with `one_line` (D3); verify the integration tests see the same shim texts
- [x] 1.3 Name error bindings `error` and the request limit's constant; verify clippy is clean

## 2. The binaries

- [x] 2.1 The shim's `main` prints `<name>: <chain>` and returns its status; `run` returns `ShimError` (D5, D6); verify no `process::exit` is left in `crates/askroot`
- [x] 2.2 The dialog's `main` prints the chain and `deny` and chooses the status from `DialogError` (D7); verify its unit tests pass

## 3. The launcher

- [x] 3.1 Add `RootError` to `askroot.rs`; `bwrap_args`, `Host::bind` and `run_as_root` return it, `RunError::AskRoot` takes it with `#[from]` and `run()` propagates it (D2); verify no `die` is left in `askroot.rs`
- [x] 3.2 Check `dup2` and `prctl` in the runner child and name its statuses (D8); verify no `?` lies between its `fork` and its `exec` or `_exit`
- [x] 3.3 Say in ARCHITECTURE.md ("Root on request") how a refused or failed request reaches the app and the run; verify the text matches the code

## 4. Verification

- [x] 4.1 An integration test of a failed request through the binary (D10); verify it passes
- [x] 4.2 `just p` green, and the integration suite passed 10 times in a row after the last change

## Workflow follow-up

- Archive the change after the user's review; cut its phase from PLAN.md in the same commit.
- Bump `sandpad-askroot`'s minor version at its next release (D9).
