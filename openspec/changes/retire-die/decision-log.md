# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-11) — Taken into work after the three changes before it

- **Status:** accepted
- **Decided by:** user
- **Question:** With type-askroot-errors, type-ui-errors and type-net-errors still to do, the user was told they could run in parallel and that this change waits for them.
- **Decision:** "archive build-helpers-for-tests and start in parallel using opus. After all retire-die using fabel"
- **Alternatives:** None raised.
- **Consequences:** The change is built on a branch that holds the three, before any of them is on a base branch.

## D2 (2026-12-11) — Three variants for the memory file, with the texts `die` printed

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design named one `Memfd { label, source }`. The helper fails in three steps that print three texts today: `memfd_create`, `dup`, `writing <label> to memory`.
- **Decision:** `Memfd { source }`, `Dup { source }`, `WriteMemory { label, source }`.
- **Alternatives:** One variant with one text — two of today's three lines would change, for no gain (design-typed-errors D3).
- **Consequences:** None beyond the enum.

## D3 (2026-12-11) — The helper's callers pass `UtilError` on in their own error

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Four functions in four modules only call `memfd_bind_args` and add a path. What do they return?
- **Decision:** Their module's error, which takes `UtilError` with a transparent `#[from]` — `BoxError::Memory`, `JoinError::Memory` — so `owned::args`, which already returns `BoxError`, needs nothing more. `tty::ttyexec_args` returns `UtilError` itself: `tty` has no error enum (type-net-errors D5), and one made for a single pass-through variant would say nothing.
- **Alternatives:** All four returning `UtilError` — `owned::args` would then need the variant anyway. A variant with a text of its own — there is no fact to add to "writing sandpad-keeper to memory".
- **Consequences:** The line a user reads is unchanged: `sandpad: memfd_create: <error>`.

## D4 (2026-12-11) — `process::exit` is forbidden everywhere, `main` included

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design had the three `main.rs` files allow `std::process::exit` on their `main`. After the changes before this one, none of the four `main` functions calls it: each returns an `ExitCode`.
- **Decision:** The lint has no exemption.
- **Alternatives:** Allowing it in `main` as designed — an allowance nothing uses, and `exit` there would skip the destructors `main` now runs.
- **Consequences:** A forked child still ends with `libc::_exit`, which the lint does not name (design-typed-errors D5).

## D5 (2026-12-11) — A run without `HOME` is the test

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which failure of this change is shown through the binary?
- **Decision:** `HOME` removed from the environment: one line, `sandpad: HOME is not set`, status 1. The memory-file failures need the kernel to refuse a memfd and are not provoked.
- **Alternatives:** None that is deterministic.
- **Consequences:** None.
