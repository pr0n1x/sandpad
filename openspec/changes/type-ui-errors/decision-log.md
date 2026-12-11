# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-11) — The scope and shape are those the design change captured

- **Status:** accepted
- **Decided by:** user
- **Question:** design-typed-errors captured this change with its proposal and design; after type-join-errors and build-helpers-for-tests the user was asked what comes next.
- **Decision:** "archive build-helpers-for-tests and start in parallel using opus. After all retire-die using fabel"
- **Alternatives:** None raised.
- **Consequences:** The proposal and design stand as captured, but for D2 to D7. The change runs beside the other wave-2 children, in `crates/ui` only.

## D2 (2026-12-11) — A notification walks `source()`; the editor takes no eyre

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** A notification shows an error and its causes on one line. Is that eyre's `{:#}`, or a helper of the editor's own? And does `main` print through eyre?
- **Decision:** `one_line` in `main.rs` walks `source()` and joins the texts with `: ` — the line eyre's `{:#}` prints — and every notification and the closed-window `eprintln` of a failed launch go through it. `main` prints `sandpad-ui: {error}`: its only error, `UsageError`, has no cause, so eyre would add nothing, and the crate does not depend on it.
- **Alternatives:** `eyre::Report::new(error)` at each notification — eyre outside `main`, which the convention keeps to the edge. Adding eyre for `main` alone — a dependency that formats a chain of one.
- **Consequences:** Every text a notification showed stays as it was (design-typed-errors D3); the tests assert through `one_line`.

## D3 (2026-12-11) — `IconError` is the script's two failures

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design lists `IconError` as `Read`, `Render` and `Write`. `icon::badge` reads, draws and writes nothing itself: it runs `sandpad-icon.sh`. What are its variants?
- **Decision:** `Run { source }` — the script cannot be run — and `Failed { said }`, the last line of its stderr.
- **Alternatives:** The design's three — none of them can happen in this code.
- **Consequences:** The texts are today's.

## D4 (2026-12-11) — `DesktopError` names a bad file name, and a temporary file left behind

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design gives `DesktopError` `Exists`, `CreateDir`, `Write { path, source, left: Option<PathBuf> }` and `Remove`. `target_for` also refuses an id that is not a plain file name, and the text of a write whose temporary file stays names the error of its removal too. How are those carried?
- **Decision:** A variant `BadId { id }`, and two write variants: `Write { path, source }` and `WriteLeft { path, temporary, left, source }`, where `left` is the removal's `io::Error`.
- **Alternatives:** One `Write` with `left: Option<PathBuf>` — it drops the removal's error from the text. One `Write` with an optional pair — a message that thiserror cannot write without a helper.
- **Consequences:** The texts are today's.

## D5 (2026-12-11) — The editor's `RunError` names the program; a clone of the log is the log

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design gives `RunError` `Spawn { source }`, `Log { source }` and `Failed { status, said }`. Today's texts also say there is no command, name a program that is not in PATH, and lose track of a running command; and a failed `try_clone` of the log file returned the bare `io::Error` text. What does the enum hold?
- **Decision:** `NoCommand`, `Log { source }`, `NotInPath { program }`, `Spawn { program, source }`, `Lost { source }` and `Failed { status, said }`, whose text is how the command ended with its last stderr on the next line. The failed clone is `Log`, so it reads `cannot keep the command's messages: <error>`.
- **Alternatives:** A variant for the clone alone — the user can do nothing different about it.
- **Consequences:** One text changes, on a path that names nothing today (design-typed-errors D3 allows it).

## D6 (2026-12-11) — `SaveError` holds the draft's own checks

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design has `SaveError` take `DesktopError` and `IconError` with `#[from]`. `write_draft` and `badge_request` also refuse a draft with no name, no command, a base icon that is not found, a badged icon name that is not a file name, and a flag of the user's own. Where do those go?
- **Decision:** In `SaveError`, in `editor.rs` beside `badge_request`: `NoName`, `NoCommand`, `NoBaseIcon { base }`, `BadIconName { name }`, `OwnFlag`, and `Desktop`/`Icon` with `#[from]` and `#[error(transparent)]`, so a notification reads the lower error's text alone, as today.
- **Alternatives:** A separate `DraftError` for the checks — two enums for one save, both shown the same way. A `SaveError` message of its own over the lower errors ("cannot save") — the notification's title already says "Not saved".
- **Consequences:** None beyond the texts, which are today's.

## D7 (2026-12-11) — `main` returns `ExitCode`; the editor's warnings stay where they are decided

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How does `main` end the process for `--help` and a usage error, and what happens to the editor's other `eprintln` lines — a theme that does not load, `update-desktop-database` failing, a launcher named on the command line that is not there?
- **Decision:** `parse_args` takes the arguments and returns `Result<Option<Start>, UsageError>`, `None` for `--help`; `main` returns `ExitCode` — 0 after the usage text, 2 after a usage error, as today. The three warnings stay `eprintln` lines in the function that decides the editor goes on without the step (design-typed-errors D4), with their error bound as `error`.
- **Alternatives:** An enum for "help or start" — one more type for a two-way answer. Showing the warnings in the window — a change of behaviour, out of scope.
- **Consequences:** The `.ok()` on a window that has closed and the `expect` on opening the window stay: the gpui event code is a non-goal of the design.
