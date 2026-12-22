# Proposal

## Why

Reusing the network, access and time zone settings from
[ai-harness-cage](../2026-12-23-ai-harness-cage/proposal.md) requires repeating many
arguments. Named profiles let several commands share those settings and
override individual options for one run.

## What Changes

- **BREAKING** Move host grants to `-a LIST` / `--allow LIST`.
  Reserve `-p NAME` / `--profile NAME` for one profile in
  `~/sandpad/profile.toml`. Launchers using the old grant syntax need edits.
- Apply explicit CLI settings over profile settings before validating
  the combination and matching a running sandbox. Repeated CLI options
  replace the corresponding profile list as a group.
- `--save-profile NAME` previews the effective sandbox options, warns
  about creating or replacing that entry and requires confirmation.
  Save only reusable Sandpad options and exit without launching an app.
  Preserve other profiles. Never save a system reset.
- Preserve profile references and explicit overrides in sandpad-ui.
  Update README.md and ARCHITECTURE.md with usage and launch order.

## Capabilities

### New Capabilities

- `sandbox-profiles` covers selecting, overriding and saving named
  configurations and the grant option spelling.

### Modified Capabilities

- `failure-reporting` uses the new root grant in the confinement scenario.

## Impact

The launcher CLI, profile storage, sandbox identity, helper diagnostics,
desktop launcher editor and tests change together. Add a TOML editor
dependency. Existing user files and desktop entries are never migrated
automatically.
