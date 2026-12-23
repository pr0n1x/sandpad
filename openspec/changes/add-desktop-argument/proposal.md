# Proposal

## Why

A sandboxed launcher already has a desktop entry. Passing its location through
the desktop's `%k` field lets Sandpad identify the launcher even when several
entries run the same executable.

## What Changes

- Accept `--desktop FILE` and derive the application ID from the desktop filename.
- Support profile defaults, explicit overrides and editing or testing a launcher in sandpad-ui.
- Document the option in README.md and its handling in ARCHITECTURE.md.

## Capabilities

### New Capabilities

### Modified Capabilities

- `app-launch` covers the desktop entry supplied with an invocation and editor expansion.

## Impact

The launcher, its public CLI and the desktop editor share this option.
The sandbox keeps its private session bus.
