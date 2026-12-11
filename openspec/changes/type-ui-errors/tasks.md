# Tasks

## 1. The editor's modules

- [x] 1.1 Add `DesktopError` to `desktop.rs` (D4) and return it from `target_for` and `write_entry`; verify the unit tests assert on the clash, a bad id and a failed write by their text
- [x] 1.2 Add the editor's `RunError` to `run.rs` (D5) and return it from `start` and `Started::poll`; verify the existing launch tests pass on the texts they asserted before
- [x] 1.3 Add `IconError` to `icon.rs` (D3) and return it from `badge`; verify a unit test asserts on the text of a failed badge
- [x] 1.4 Add `SaveError` to `editor.rs` (D6) and return it from `badge_request` and `write_draft`; verify no `Result<_, String>` is left in `crates/ui/src`
- [x] 1.5 Show every error in a notification through `one_line` (D2); verify the notifications of save and launch, and the closed-window line, all go through it
- [x] 1.6 Return `Result<Option<Start>, UsageError>` from `parse_args` and an `ExitCode` from `main` (D7); verify no `process::exit` is left in `crates/ui/src` and a unit test asserts on each usage text
- [x] 1.7 Bind the errors of the changed code as `error`; verify by grep
- [x] 1.8 Say in ARCHITECTURE.md ("sandpad-ui") how the editor's failures are shown; verify the text matches the code

## 2. Verification

- [x] 2.1 `just p` green

## Workflow follow-up

- Archive the change after the user's review; cut its phase from PLAN.md in the same commit.
