# Proposal

## Why

Direct Docker invocations currently require repeating the grant from
[add-docker-access](../2026-12-23-add-docker-access/proposal.md) on every run.

## What Changes

- Infer `-a docker` for the system Docker CLI launched directly.
- Document the effect in README.md, CLI help and ARCHITECTURE.md.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `docker-access` gains an implicit grant for direct Docker launches.

## Impact

The launcher derives the grant at run time. Saved profile settings and
other applications keep their existing behavior.
