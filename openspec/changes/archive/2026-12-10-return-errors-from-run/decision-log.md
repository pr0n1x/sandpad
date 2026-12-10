# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-10) — The scope and shape are those the design change captured

- **Status:** accepted
- **Decided by:** user
- **Question:** design-typed-errors captured this change with its proposal and design; the user reviewed them and was asked what comes next.
- **Decision:** "commit, archive the design change and start return-errors-from-run"
- **Alternatives:** None raised.
- **Consequences:** The proposal and design stand as captured: `RunError`, `run()` returning it, `main` reporting, `CliError` derived, the 12 `die` calls of `lib.rs`.

## D2 (2026-12-10) — `main` returns its status; it does not call `exit`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design has `main` end with `std::process::exit(error.exit_status())`. `run()` already returns an `ExitCode` on success. Does `main` need `exit` for the failure?
- **Decision:** No. `main` is `fn main() -> ExitCode`: it returns the code `run()` gave, or prints the failure and returns the error's status as an `ExitCode`. No function of the launcher calls `process::exit` once the modules are converted.
- **Alternatives:** `process::exit` in `main`, as the design had it — the same result through a call `retire-die` then has to exempt from its lint.
- **Consequences:** `RunError::exit_status()` returns `ExitCode`. A status reaches the system as its low eight bits, as `exit` did with it.

## D3 (2026-12-10) — The guards are proved by a run that fails after the layers are mounted

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The new requirement says a failed run undoes what it set up. Which failure can a test provoke after `Cleanup` exists?
- **Decision:** A `--root` run with `XDG_RUNTIME_DIR` unset: the box's layers are mounted before the variable is read (`lib.rs:379`). The test asserts status 1, the message, and that nothing is mounted under the box afterwards.
- **Alternatives:** A failed `bwrap` — it fails inside `bwrap`, not in the launcher. A unit test of `Cleanup` — it would test the guard, not that an error path reaches it.
- **Consequences:** One integration test; it needs `fuse-overlayfs`, like the other layer tests.
