# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-10) — The scope and shape are those the design change captured

- **Status:** accepted
- **Decided by:** user
- **Question:** design-typed-errors captured this change with its proposal and design; after return-errors-from-run the user was asked what comes next.
- **Decision:** "commit, archive and start type-box-errors"
- **Alternatives:** None raised.
- **Consequences:** The proposal and design stand as captured, but for D2.

## D2 (2026-12-10) — `unroot` is converted with `net`, not here

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The captured design put `unroot` with the box modules. Its one `die` (`unroot.rs:114`, `nsenter` cannot be run) is in `map`, which only `net::run` calls, and `net::run` returns a bare status until type-net-errors. What does `map` return into?
- **Decision:** Nothing yet: `unroot` keeps its `die` and moves to type-net-errors, where its caller can take the error.
- **Alternatives:** Converting it here and ending the process in `net::run` on its error — a temporary `die` at the call site, which the order of the changes exists to avoid (design-typed-errors D14). Turning the failure into the "runs as nobody" warning `map` already gives — a behaviour change nobody asked for.
- **Consequences:** `BoxError` has no `Nsenter` variant; `NetError` gets it. The proposals, designs and PLAN.md of both changes say so.

## D3 (2026-12-10) — One `Create` variant for every directory the box needs

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design listed `CreateHome` and `CreateMountpoint`. Both print `cannot create <path>` with the system's error. Two variants or one?
- **Decision:** One, `Create { path, source }`: the path says which directory it was.
- **Alternatives:** Two variants with one text — a distinction no caller reads.
- **Consequences:** `Remove` likewise stands for any of the layer directories `--reset-system` removes.

## D4 (2026-12-10) — A lock that failed to lock is not a `LayerLock`

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** `LayerLock::acquire` built the `LayerLock` and then locked its two bytes, ending the process when a lock failed. Returning the error from there would drop the `LayerLock`, whose `Drop` unmounts the box's layers when it finds itself alone — from a run that never held the lock.
- **Decision:** The bytes are locked on the plain file, through a free function `set_lock`, and the `LayerLock` is built only once both are held.
- **Alternatives:** A flag in `LayerLock` saying whether it is armed — state to keep right, for a case construction order removes.
- **Consequences:** `LayerLock::set` is a call of `set_lock` on its file.
