# Tasks

## 1. The ban

- [x] 1.1 Deny `let_underscore_must_use` and `let_underscore_untyped` for the workspace and inherit them in the three crates; verify clippy reports every `let _ =`
- [x] 1.2 State the rule in AGENTS.md under "Code & architecture"; verify it names the lints and the helpers

## 2. The launcher

- [x] 2.1 Add `or_warn`, `absent_ok` and the shared test `scratch` to `util.rs`; verify the unit tests of `util`, `cli` and `boxdir` use the one `scratch`
- [x] 2.2 `net.rs`: end the run when the `--snap` limit cannot be set, report the ping range, `resolv.conf` and the release write; update the `--snap` paragraph of README.md; verify clippy is clean for the file
- [x] 2.3 `boxdir.rs`: stamp only after a clean labelling pass, label read-only files, report the other steps; verify `marking_labels_unrecorded_files_only` covers a mode-444 file
- [x] 2.4 `join.rs`, `lib.rs`, `uevent.rs`, `cli.rs`: handle each result per the design; verify clippy is clean for the files

## 3. askroot and sandpad-ui

- [x] 3.1 askroot: the reply to the shim and the dialog and socket tests; verify `cargo test -p sandpad-askroot`
- [x] 3.2 sandpad-ui: saving, the log tail, `update-desktop-database`, the closed-window notification, the unused `window` parameter; verify `cargo test -p sandpad-ui`

## 4. Verification

- [x] 4.1 `just p` green, and no `let _ =` left under `crates/`

## Workflow follow-up

- Archive the change after the user's review.
