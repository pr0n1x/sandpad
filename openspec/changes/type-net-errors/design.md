# Design

## Context

`die` sites: `net.rs:29` (`pipe`), `:44` (`fcntl`), `:190` (no such
interface), `:354` (run `bwrap`), `:377` (`bwrap` reported no child
pid), `:395`, `:419` (`pasta` failed), `:461` (`--snap` limit), `:489`
(wait for `bwrap`). `:395`, `:419` and `:461` call
`kill_all(&[child_pid, child.id()])` before `die`. `unroot.rs:114` (cannot run `nsenter`), reached only
from `net::run` (type-box-errors D2). `uevent.rs:60` is a
forked child's `_exit` with the relay's status. `tty::Terminal`
(`tty.rs:107`) hands the foreground group back on drop.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- No `die` in `net`; nine sites become `NetError` variants with today's
  texts.
- The processes of a half-started sandbox are killed on every error
  path, by one guard.

**Non-Goals:**
- `in_netns` commands whose result is deliberately read as "until none
  is left" (the route deletions).
- The relay loop of `uevent`.

## Approach

`NetError`: `Pipe { source }`, `Fcntl { source }`,
`NoInterface { iface }`, `Bwrap { source }`, `NoChildPid`,
`Pasta { iface: Option<String> }` (the first interface's text names the
`passt` package, as now), `SnapLimit`, `WaitBwrap { source }`, `Nsenter { source }` (`unroot`).

`Started`, a guard local to `net::run`, holds the pids of `bwrap` and of
its child and calls `kill_all` in `Drop` unless disarmed; it is disarmed
once the app has been released. The three hand-written `kill_all` calls
go.

`net::config` (interface lookup) and the pipe constructors return
`Result<_, NetError>`.

## Risks / Trade-offs

- [The guard kills a sandbox that started correctly] → it is disarmed at
  the line that releases the app; a test runs `-n` to completion.
- [`--snap` under `-n`] → its text is the one
  `openspec/specs/failure-reporting` names.
