# Design

## Context

`die` sites: `boxdir.rs:61` (create the box home), `:77` (`--reset-system`
on a box in use), `:90` (remove a system layer), `:173` (open the lock
file), `:180` (lock it), `:312` (`fuse-overlayfs` is not installed),
`:364` (create a mountpoint), `:379` (`fuse-overlayfs` failed to mount);
`owned.rs:87` (`--own`: a path that is not in the sandbox), `:120`
(`--own`: more than `MAX` files). `LayerLock`
(`boxdir.rs:225`) unmounts the layers on drop when it is the last user.
Neither module forks. `unroot`, captured with this change, moves to
type-net-errors (D2).

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- No `die` in the two modules; every failure is a `BoxError` variant
  with today's text.
- A setup that fails halfway drops its `LayerLock`.

**Non-Goals:**
- `mark_root`'s counting of unlabelled files, which reports and goes on.
- The functions that answer a question with `bool` (`has_layer`,
  `is_mountpoint`).

## Approach

`BoxError` has a variant per site, carrying the path or name the message
shows and the `io::Error` as `source`: `Create { path }` (the box home
and the layers' directories read the same, D3), `InUse { path }`,
`Remove`, `OpenLock`, `Lock`, `NoFuseOverlayfs`, `Mount { dir }`,
`OwnOutside { path }`, `OwnTooMany { max }`. All are built with `map_err` or `Err(…)`: each
carries a fact, so none takes `#[from]`.

`boxdir::resolve`, `reset_system`, `LayerLock::acquire`, `mount_layer`
and the `--own` collector return `Result<_, BoxError>`; `lib.rs` calls them with
`?`.

`LayerLock::acquire` takes the two byte locks on the open file before it
builds the `LayerLock`: a failure between them returns with the file
closed, which releases what was taken, and no `Drop` runs for a lock that
was never held (D4).

## Risks / Trade-offs

- [`LayerLock::drop` now runs after a failed mount and unmounts layers
  another step of the same failed setup had mounted] → intended; the
  tasks check it leaves layers alone when another sandbox uses the box
  (`alone()`).
- [Texts drift] → the unit tests of `boxdir` and the integration tests
  for `--own` and the system layers.
