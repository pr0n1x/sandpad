# Proposal

## Why

The host machine ID is visible even in a sandbox with a private hostname.
Extend the [sandbox configuration options](../archive/2026-12-23-ai-harness-cage/proposal.md) so an app can use its own machine ID.

## What Changes

- Add `--machine-id ID` and `--machine-id random` for the standard machine ID files.
- Provide a standalone generator for fixed IDs saved in box profiles.
- Keep the choice in profiles, desktop launchers and sandbox matching.
- Document usage and scope in README.md and launch behavior in ARCHITECTURE.md.

## Capabilities

### New Capabilities

- `sandbox-machine-id` — choose the ID presented to apps in a sandbox.

### Modified Capabilities

## Impact

The launcher, profile parser, editor and integration tests change. Existing launches keep their default view.
