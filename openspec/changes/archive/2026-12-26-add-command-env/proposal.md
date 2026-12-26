# Proposal

## Why

Applications such as Claude Code need environment settings scoped to one launch or [saved profile](../archive/2026-12-23-add-profiles/proposal.md).

## What Changes

- Accept repeatable `-e NAME=VALUE` and `--env NAME=VALUE`.
- Save environment settings by name in profiles and retain them through launcher edits.
- Document command scope in README.md and launch paths in ARCHITECTURE.md.

## Capabilities

### New Capabilities

### Modified Capabilities

- `app-launch` — set the environment of individual commands.
- `sandbox-profiles` — persist and override variables by name.

## Impact

The launcher, profile reader and writer, editor and their tests change. Local Claude settings stay outside the repository.
