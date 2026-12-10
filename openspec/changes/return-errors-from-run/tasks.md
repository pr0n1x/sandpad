# Tasks

## 1. The edge

- [x] 1.1 Add `thiserror` and `eyre` to the workspace and to `crates/sandpad`, and a `clippy.toml` forbidding eyre's `context` and `with_context`; verify `cargo machete` and clippy pass
- [x] 1.2 Derive `cli::CliError` with thiserror, keeping its variants, `conflict()` and `exit_status_code()`; verify the `cli` unit tests pass unchanged
- [x] 1.3 Add `RunError` with a variant per `die` of `lib.rs` and `exit_status()`; make `run()` return `Result<ExitCode, RunError>` with no `die` and no `exit` left in `lib.rs`; verify by grep
- [x] 1.4 Make `main` print a failure as one line and return the status, a usage error through clap; verify `usage_errors_and_help_through_the_binary` passes
- [x] 1.5 Add the integration test of D3; verify it fails on the 0.3.0 behaviour (layers left mounted) and passes now
- [x] 1.6 Update ARCHITECTURE.md ("Life of a run": where a run ends) and record the release binary's size before and after in design.md; verify the section matches `lib.rs`

## 2. Verification

- [x] 2.1 `just p` green

## Workflow follow-up

- Archive the change after the user's review; cut its phase from PLAN.md in the same commit.
