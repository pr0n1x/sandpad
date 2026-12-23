# Proposal

## Why

Identical path strings can name different files on the host and in a box.
Native Wayland file drops need translation when both sides can already
reach the same object through different paths.

## What Changes

- Add `-a dndwhost` for native Wayland file drops in both directions
  and between participating boxes. Keep existing behavior when omitted.
- Translate whole groups using existing home and share mappings. Reject
  unreachable groups and unsupported moves without downgrading to copy.
- Update README.md and ARCHITECTURE.md with usage, mapping checks,
  protocol limits and lifecycle in the implementation commit.

## Capabilities

### New Capabilities

- `wayland-dnd` governs translation of local file offers between filesystem views.

### Modified Capabilities

## Impact

Launcher, Wayland socket setup, mapping logic, grants, profiles,
editor and join matching. Independent of the desktop portal change.
