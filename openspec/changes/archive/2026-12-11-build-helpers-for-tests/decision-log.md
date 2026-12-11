# Decision log

Append-only and chronological. One entry per decision, numbered within the
change; an accepted entry is never edited — a change of mind is a new entry
that names the one it supersedes. `design.md` cites entries by id.

## D1 (2026-12-11) — The change is taken into work as captured

- **Status:** accepted
- **Decided by:** user
- **Question:** The change was captured with four approaches and the agent's leaning (the tests build what they run, with a build line in `just test` beside it); the user was asked to approve committing it.
- **Decision:** "commit and start build-helpers-for-tests"
- **Alternatives:** None raised.
- **Consequences:** The choice among the approaches was left to the agent (D2).

## D2 (2026-12-11) — The tests build the helpers; the recipe does not

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which of the design's approaches, and is the build line in `just test` still wanted beside approach 3?
- **Decision:** Approach 3 alone: `tests/sandpad.rs` runs `cargo build --bins --package sandpad-askroot`, in the profile of the `sandpad` under test, once per run, from `Scratch::new` — which every integration test goes through.
- **Alternatives:** Adding the recipe line as well — with approach 3 in place it builds nothing the tests would not, and a fresh build costs the nested cargo about a tenth of a second. Building only in the tests that pass `-p root` — a list to keep right as tests are added.
- **Consequences:** A bare `cargo test -p sandpad` is covered too. The test binary calls cargo, taken from `CARGO`.

## D3 (2026-12-11) — The timeout did not come back in 35 full runs; closed

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** The design left the number of runs to be agreed with the user. How long is the timeout looked for?
- **Decision:** 35 runs of `just p` with the helpers built by the tests, 30 of them after a forced rebuild of the launcher as in the run that failed: no failure. Together with the 97 runs of the suite of 2026-12-10 that is one timeout in 133. It is recorded as not reproduced and not looked for further; `Pty::until` now names the wait that gives up, and a failed test's scratch directory is kept, so the next occurrence can be read.
- **Alternatives:** More runs — the user's to ask for. A change of its own for the timeout — nothing to put in it but this entry.
- **Consequences:** Whether the stale shim was its precondition stays unknown: the failure was not reproduced under either pairing.
