# Design

## Context

`die` sites: in `net.rs`, `Pipe::new` (`pipe`), `Pipe::inherit`
(`fcntl`), `configure` (no such interface), and in `run`: run `bwrap`,
`bwrap` reported no child pid, the first interface's `pasta` failed, a
further interface's `pasta` failed, the `--snap` limit, wait for
`bwrap`. The two `pasta` sites and the `--snap` limit call
`kill_all(&[child_pid, child.id()])` before `die`, the missing child pid
`kill_all(&[child.id()])`. `unroot::map` dies when `nsenter` cannot be
run, reached only from `net::run` (type-box-errors D2). `uevent.rs`'s
relay is a forked child that `_exit`s with its status. `tty::Terminal`
hands the foreground group back on drop.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- No `die` in `net` or `unroot`; the ten sites become `NetError`
  variants with today's texts.
- The processes of a half-started sandbox are killed on every error
  path, by one guard.

**Non-Goals:**
- `in_netns` commands whose result is deliberately not an error: the
  route deletions, read as "until none is left", and the DNS route of a
  further interface (D6).
- The relay loop of `uevent`, and `uevent`'s and `tty`'s signatures
  (D5).

## Approach

`NetError`: `Pipe { source }`, `Fcntl { source }`,
`NoInterface { iface }`, `Bwrap { source }`, `NoChildPid`, `Pasta`
(the first interface's; its text names the `passt` package, as now),
`PastaVia { iface }` (D3), `SnapLimit`, `Nsenter { source }`
(`unroot`), `WaitBwrap { source }`. All are built in the open; none
only passes a lower error on.

`Started`, a guard local to `net::run`, holds the pids of `bwrap` and of
its child until `bwrap` has been waited for, and the udev relay's until
it drops (D2). Its `Drop` kills what it still holds and reaps `bwrap`
and the relay; `kill` and `waitpid` are checked, with warnings (D4). The
hand-written `kill_all` calls go.

`net::configure`, `Pipes::new` and `net::run` return
`Result<_, NetError>`, and `unroot::map_or_warn` `Result<(), NetError>`.
`RunError` takes `NetError` with `#[error(transparent)]` and `#[from]`;
`run()` propagates it with `?`.

`uevent` and `tty` keep their `io::Result` functions; the callers that
warn keep warning (D5).

## Risks / Trade-offs

- [The guard kills a sandbox that started correctly] → it lets go of
  `bwrap` and the init once `bwrap` has been reaped; the `-n` tests run
  to completion with the app's status.
- [`--snap` under `-n`] → its text is the one
  `openspec/specs/failure-reporting` names.
- [A stub `pasta` stands in for a real failure in the test] → it fails
  where a missing or broken `pasta` does, after `bwrap` started (D7).
