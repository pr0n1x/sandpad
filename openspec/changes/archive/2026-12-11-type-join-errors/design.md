# Design

## Context

`die` sites: `join.rs:138`, `:237`, `:373` (open a registry file), `:232`
(create the registry directory), `:317` (`-z` mismatch), `:375` (lock),
`:492` (`memfd_create`), `:499` (write the minder), `:502` (`pipe`),
`:504`, `:611` (cannot join the running sandbox), `:509`, `:617`
(`fork`). Forked-child exits: `:520` (the intermediate child of a
detached run), `:528` (its `fail`, after writing to the pipe), `:631`,
`:638` (the attached run's child). `join::run` returns the status as
`i32`, 127 when the detached child reported a failure. The registry
holds an `flock` for as long as the `Registry` lives.

The convention is `.agents/skills/rust-errors`; the decisions behind it
are in the log of design-typed-errors (D3 for what a user sees, D4 for
warnings, D5 for forked children, D15 for thiserror and `#[from]`).

## Goals / Non-Goals

**Goals:**
- No `die` in `join`; 13 sites become `JoinError` variants with today's
  texts, the `-z` mismatch text included.
- The registry's lock is released by `Registry` dropping on the error
  path.

**Non-Goals:**
- The protocol between the forked children and the parent.
- The status 127 of a detached run that did not start: it is a value
  `join::run` returns, not an error (design-typed-errors D3).

## Approach

`JoinError`: `Open { path, source }`, `CreateDir { path, source }`,
`Lock { path, source }`, `Mismatch { listing }` (what `mismatch()`
builds), `Memfd { source }`, `WriteMinder { source }`, `Pipe { source }`,
`Fork { source }`, `Wait { source }` (D3), and `Enter(#[from] EnterError)`
(D2): the variant adds nothing to the call that failed, so `enter(pid)?`
is enough. The others are built in the open.

`Registry::open`, `find`, `daemon`, `Daemon::into_watcher` and
`join::run` return `Result<_, JoinError>`. `Registry::open` checks the
`flock` it used to call unchecked (D4). `join::run` keeps returning the app's status, or
127, as `Ok`.

In a forked child the `fail` closure stays as it is: it writes the text
to the pipe and calls `_exit(127)`. The parent reads the pipe; a
non-empty text is printed and yields status 127 as now.

## Risks / Trade-offs

- [An error returned between `fork` and `exec` would run the parent's
  code in the child] → no `?` is written between the two; the tasks list
  each fork and its span.
- [The mismatch listing is long and asserted on by tests] → it is kept
  as one string in the variant.
