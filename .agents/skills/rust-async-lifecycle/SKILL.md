---
name: rust-async-lifecycle
description: Startup, cancellation and graceful shutdown of Sandpad's Rust processes and async tasks. Use before spawning a task, writing a loop that waits or sleeps, adding a select!, touching main, signal handling, startup or shutdown, or when a binary does not exit on SIGINT/SIGTERM.
---

# Async lifecycle

**Every binary must exit promptly on SIGINT and SIGTERM, even during
startup and shutdown.** Needing SIGKILL is a bug. Read the relevant parts
of [ARCHITECTURE.md](../../../ARCHITECTURE.md) before changing a process
or proxy lifetime.

## Who owns shutdown

- Give each service one shutdown owner. In the launcher, preserve signal
  forwarding to the sandbox and the rules for reaping children in `net.rs`
  and `join.rs`. A proxy must not take over process signal handling.
- Pass workers a way to observe shutdown. For a single worker, the owner
  can keep a Tokio `oneshot::Sender` and give the worker the receiver.
  Treat the owner dropping its sender as a stop signal too.
- Cancel down the ownership tree. A worker can stop its own children.
  Report a fatal error to the owner so it can explain the failure and
  shut down its remaining work.

## Observing shutdown

- Race waits against shutdown with `tokio::select!`. When shutdown must win
  over ready work, use `biased;` with the shutdown branch first. Check that
  dropping the losing futures leaves state consistent.
- Cover sleeps, receives, lock acquisition and I/O that can wait on a
  silent peer. Use a named timeout where a deadline is appropriate.
  An enclosing future that cancels the entire operation can own this wait.
- Keep blocking or CPU-heavy work off the current-thread runtime.
  A running `spawn_blocking` job cannot be aborted. Keep it short, check
  for cancellation between steps or isolate it so it cannot delay exit.

## Spawning and draining

- Keep handles for spawned work and observe its completion. Use a
  `JoinSet` for a group of workers. Handle both task failures and join
  errors, including panics. Decide which failures stop the service.
- Stop accepting work, notify workers and bound shutdown waits with named
  timeouts. Close owned descriptors and reap children. A stalled client
  must not delay shutdown of the sandbox.
- Allow a runtime to drop in-flight work only when its resources are
  released on drop or the owner can reconcile them. Check what happens
  on abrupt termination as well as graceful exit.

## Checking it

- Test cancellation during a pending operation. Bound the join and assert
  on cleanup as well as completion.
- For a new binary or command path, send SIGINT and SIGTERM in separate
  runs during its longest wait. Verify prompt exit and check for leftover
  processes and mounts. Follow `rust-testing` for scratch space and deadlines.
