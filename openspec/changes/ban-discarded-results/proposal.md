# Proposal

## Why

The code base drops results with `let _ = …` in 61 places. Most are
harmless, but two hide a failure that breaks what sandpad promises: a
`--snap` user-namespace limit that is not applied lets the app start
unlimited, and system files that could not be labelled root's are stamped
as labelled, so no later run comes back to them. Others fail with no
message at all — a sandbox that was not recorded, a detached run reported
as started.

## What Changes

- `let _ = …` is banned in the whole workspace, tests included, by two
  clippy lints set to `deny` in the workspace manifest; every one of the 61
  places handles its result.
- **BREAKING**: a `--snap` run whose user-namespace limit cannot be set
  ends with an error before the app starts.
- A read-only system file of the box is labelled root's like any other;
  when a file cannot be labelled, the run says so and the next run tries
  it again.
- A step a run goes on without — recording the sandbox, the sandbox's
  `resolv.conf`, the box's dpkg status, the shadowed dpkg and apt locks,
  the ping range, cleanup of its own files — says that it failed.
- A detached run whose start could not be confirmed is reported as failed.
- `README.md`: the `--snap` paragraph says the run ends when the limit
  cannot be set. `AGENTS.md`: the rule, under "Code & architecture".

## Capabilities

### New Capabilities
- `failure-reporting`: what a run does when one of its own steps fails —
  which failures end it, which are said and survived.

### Modified Capabilities

## Impact

`crates/sandpad` (`boxdir.rs`, `join.rs`, `net.rs`, `lib.rs`, `uevent.rs`,
`cli.rs`, `util.rs`, the integration tests), `crates/askroot`, `crates/ui`;
the workspace `Cargo.toml` and each crate's manifest for the lints. No new
dependency. New lines on stderr where a step used to fail silently.
