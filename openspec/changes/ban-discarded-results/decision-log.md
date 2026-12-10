# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-10) — `let _ =` is banned in the whole code base, tests included

- **Status:** accepted
- **Decided by:** user
- **Question:** After a ranking of the 61 `let _ =` statements by the harm a silent failure does, what is done about them?
- **Decision:** "ban 'let _ =' and fix entire code base"
- **Alternatives:** Fixing only the two high-ranked places and leaving the rest — not what was asked. The template's wording, which bans it in production code only — the user said the entire code base.
- **Consequences:** All 61 places change, 27 of them in tests. The ban needs a mechanism (D2) and a rule for what replaces a discarded result (D3).

## D2 (2026-12-10) — Clippy enforces the ban, from the workspace manifest

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How is the ban kept, so that a later change cannot bring `let _ =` back unnoticed?
- **Decision:** `clippy::let_underscore_must_use` and `clippy::let_underscore_untyped` are `deny` under `[workspace.lints.clippy]`, and every crate inherits the workspace lints. `just p` already runs clippy over all targets.
- **Alternatives:** A grep in `just p` — catches the spelling but not `let _: T = …`, and knows nothing of types. A written rule only — nothing checks it. `let_underscore_must_use` alone — leaves `let _ = value;` of a type that is not `#[must_use]`.
- **Consequences:** `let _ = window;` goes too: the parameter is named `_window`. A value that is deliberately not used — the task an `update` returns in a test — is passed to `drop` in a named helper that says why.

## D3 (2026-12-10) — A failed step is said and survived, unless the sandbox would be weaker without it

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** What replaces each discarded result: does the run end, warn, or stay silent?
- **Decision:** Three cases. A step whose failure leaves the sandbox weaker than asked for ends the run: the `--snap` user-namespace limit. A step the run can go on without prints one line on stderr and the run continues: recording the sandbox, `resolv.conf`, the dpkg status, the shadowed locks, the ping range, the setup lock, releasing the app, removing its own files. A failure that is the expected case is matched by its kind and stays silent: a file to remove that is not there, a directory to create that exists, a mountpoint directory that has something in it by now, a reply to a shim that is gone, a device event nobody inside listens for.
- **Alternatives:** Ending the run on every failure — a box on a filesystem without one feature would stop starting over a step it never needed. Propagating errors with `?` up to `run()` — a rewrite of the error handling of the whole launcher, which exits through `die` today; out of scope here.
- **Consequences:** `--snap` is the one breaking change. New stderr lines appear where a step used to fail silently. `util::or_warn` and `util::absent_ok` carry the two common shapes. The requirements in `specs/failure-reporting` state the three cases.

## D4 (2026-12-10) — A read-only file is labelled by lending it write access

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Labelling a file root's writes a user xattr, which the kernel refuses on a file its owner cannot write (checked: `setfattr` on a mode-444 file and on a mode-555 directory both fail with EACCES). Once the stamp is only written after a clean pass, every box holding such a file would warn and walk all its layers on every run. What is done with them?
- **Decision:** On EACCES the file gets `u+w` for the moment of the labelling and its mode back right after; the label records the real mode.
- **Alternatives:** Leaving them unlabelled and silent, as before — they stay owned by the caller inside the sandbox, the defect this change is about. Warning on each run — noise the user cannot act on.
- **Consequences:** Read-only system files in a box become root's inside the sandbox, which they were not before. The stamp is written when nothing was left unlabelled; otherwise one line names the count and the first file, and the next run walks again.

## D5 (2026-12-10) — In tests a cleanup that fails fails the test, except in `Drop`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The tests discard the result of clearing and removing their scratch directories and of killing a child. What do they do instead?
- **Decision:** Clearing a scratch directory before use accepts "not there" and panics on anything else; removing it at the end of a test is unwrapped. In a `Drop` — the integration tests' scratch directory, the pty's child — the failure is printed, not panicked on.
- **Alternatives:** Panicking in `Drop` too — a sandbox still unwinding when the directory is removed would make tests fail at random, and a panic while unwinding aborts the test binary.
- **Consequences:** The three copies of `scratch` in the launcher's unit tests become one, `util::scratch`.
