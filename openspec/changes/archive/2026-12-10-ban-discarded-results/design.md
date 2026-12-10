# Design

## Context

The launcher reports through two helpers in `util.rs`: `die` (message,
exit) and `warn` (message). Nothing returns an error up to `run()`; a
failure is handled where it happens. The 61 discarded results sit in that
style — the result of a step is dropped where a `warn` or a `die` would
have been written.

## Goals / Non-Goals

**Goals:**
- No `let _ =` in the workspace, and a lint that keeps it so (D1, D2).
- Each of the 61 places does one of three things with a failure: ends the
  run, says it, or matches it as the expected case (D3).
- The two places where a silent failure broke a promise are fixed in
  substance: the `--snap` limit and the ownership labels (D3, D4).

**Non-Goals:**
- Error propagation with `?` through the launcher; `die` and `warn` stay.
- Results dropped by other spellings — `.ok()`, a `bool` that is not
  read, `unwrap_or_default()` on a read. The lint does not see them and
  they are not audited here.
- The `unsafe` libc calls whose return value is not read.

## Approach

**The ban** (D2). `[workspace.lints.clippy]` denies
`let_underscore_must_use` and `let_underscore_untyped`; each crate has
`[lints] workspace = true`.

**Two helpers** in `crates/sandpad/src/util.rs` (D3):
`or_warn(what, result)` prints `sandpad: <what>: <error>` on failure;
`absent_ok(result)` turns "not found" into success, for removals.

**The launcher**, by file:
- `net.rs` — the `--snap` limit is checked, exit status included; on
  failure the sandbox's processes are killed and the run dies, as the
  `pasta` failures beside it do. The ping range, `resolv.conf` and the
  write that releases the app go through `warn`/`or_warn`.
- `boxdir.rs` — `mark_root` counts what it could not label and writes the
  stamp only after a clean pass; a read-only file is labelled per D4.
  Creating `.work/`, shadowing the dpkg and apt locks, the dpkg status,
  the setup lock, `make_removable` and the old rootshim's removal report
  through `or_warn`.
- `join.rs` — the registry directory dies on anything but "exists";
  `register` and the two removals report; the detach path reports a
  failure to read the child's message as a failed start.
- `lib.rs` — the `Cleanup` drop reports a file it could not remove; a
  mountpoint directory that is no longer empty stays, silently.
- `uevent.rs` — "connection refused" is nobody listening; anything else
  is said once per relay.
- `cli.rs` — a clap message that cannot be printed is said on stderr.

**askroot** — the reply to the shim is one chained result; a shim that is
gone (broken pipe, reset, not connected) is the expected case.

**sandpad-ui** — a temp file left behind is named in the error the save
already shows; `update-desktop-database` and a notification for a closed
window fall back to stderr; an unreadable log tail says so in the text
shown.

**Tests** (D5) — `util::scratch` clears and creates; the end of a test
unwraps the removal; `Drop` prints. The dialog tests send messages through
a helper that drops the returned task.

## Risks / Trade-offs

- [A step that always failed quietly on some machine now prints on every
  run] → the line names the step; the expected kinds are matched (D3).
- [The `--snap` limit failing where it was silently missing before stops
  that app from starting] → intended (D3); the message names `--snap`.
- [Lending `u+w` leaves a file writable if the run is killed between the
  two `chmod`s] → the window is two system calls, and the file is the
  caller's own in the box.
