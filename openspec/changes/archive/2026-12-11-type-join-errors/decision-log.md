# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-10) — The scope and shape are those the design change captured

- **Status:** accepted
- **Decided by:** user
- **Question:** design-typed-errors captured this change with its proposal and design; after type-box-errors the user was asked what comes next.
- **Decision:** "commit, archive and start type-join-errors"
- **Alternatives:** None raised.
- **Consequences:** The proposal and design stand as captured, but for D2 to D4.

## D2 (2026-12-10) — `enter` has an error of its own, taken with `#[from]`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `enter` returned `"pidfd_open: <error>"` or `"setns: <error>"` as a `String`, which two callers print behind two different openings: `join` ("cannot join the running sandbox") and the root helper's forked child ("cannot enter the sandbox"). What does it return?
- **Decision:** `EnterError { call, source }`, whose message is the call's name. `JoinError::Enter` takes it with `#[from]`, so the line reads `cannot join the running sandbox: setns: <error>` as before; the root helper's child, which is past its fork and prints for itself, formats the two fields.
- **Alternatives:** `JoinError::Enter { call, source }` built by `enter` itself — the root helper would then print "cannot join the running sandbox" for a request that joins nothing.
- **Consequences:** The first `#[from]` on a module's own error in the workspace: the variant carries no fact beyond its source (design-typed-errors D15).

## D3 (2026-12-10) — A `waitpid` that fails is an error, not status 1

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `join::run` returned 1 when `waitpid` on the command failed, with no message. It is a result dropped by another spelling. Keep it?
- **Decision:** It becomes `JoinError::Wait { source }`: the run prints `waiting for the command: <error>` and exits 1.
- **Alternatives:** Leaving the silent 1 — indistinguishable from a command that exited 1.
- **Consequences:** One new message, on a path that needs the kernel to refuse a wait on the launcher's own child.

## D4 (2026-12-10) — The registry lock is checked

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `Registry::open` called `libc::flock` on the registry file and did not read the result: a run could go on without the lock that keeps two starters from both finding no sandbox. The function is being converted; does the call stay unchecked?
- **Decision:** No. It goes through the module's `flock` helper, which retries on a signal, and a failure is `JoinError::Lock`.
- **Alternatives:** Leaving it for an audit of unchecked libc calls — design-typed-errors puts those out of scope in general, and has a child fix them in the functions it converts.
- **Consequences:** A run that cannot lock the registry ends with `cannot lock <path>: <error>`.

## D5 (2026-12-10) — The mismatch of a `-z` run is already tested through the binary

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which test shows a `JoinError` reaching the user unchanged?
- **Decision:** The existing integration tests of `-z` with other options, which assert on the listing and the status; no new test is added.
- **Alternatives:** A test of a registry directory that cannot be created — it would test the same path from `find`'s sibling.
- **Consequences:** None beyond the tasks' verification.
