# Proposal

## Why

Sandpad's private session bus lets applications find existing instances but
offers no host screen capture. Build on [add-desktop-argument](../2026-12-23-add-desktop-argument/design.md)
to identify the requesting launcher without giving clients the host bus.

## What Changes

- Add independent screen sharing and screenshot grants, a standalone
  color picker and explicit modifiers for persistent restoration and
  non-interactive capture.
- Keep the private bus and mediate only allowed calls, replies, events
  and descriptors. Keep the identity of each launch across joins.
- Return usable screenshot URIs while preserving host files and avoiding
  overwrites. Limit restoration to a zygote unless explicitly extended.
- Document grants and examples in README.md and lifecycle, identity,
  file handling and trust boundaries in ARCHITECTURE.md during implementation.

## Capabilities

### New Capabilities

- `desktop-portal` covers filtered access to screen capture and color picking.

### Modified Capabilities

## Impact

Launcher, profiles, editor, join matching, private bus setup, owner lifetime,
D-Bus and PipeWire descriptor transport, and integration tests. Uses the
existing sandbox-profiles contract. Wayland file drag and drop is separate.
