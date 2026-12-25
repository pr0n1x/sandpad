# Proposal

## Why

[add-media-keys](../archive/2026-12-26-add-media-keys/proposal.md) gives
every player the label Sandpad. A launcher already supplies a validated
application ID through `--desktop` that can distinguish players in a media widget.

## What Changes

- Use the effective launcher ID for the host MPRIS root properties when
  `mediactl` is granted. Otherwise label the player with the sandbox or box name
  when available and omit `DesktopEntry`.
- Associate each player with its own launch, including in shared sandboxes.
  Preserve separate registrations, the existing controls and private metadata.
- Document the launcher example and prerequisites in README.md and the
  attribution flow in ARCHITECTURE.md.

## Capabilities

### New Capabilities

### Modified Capabilities

- `media-controls` — desktop clients can identify a player by its launcher or sandbox.

## Impact

The launcher, the private bus worker and its media tests change. The
existing capture attribution mechanism can also serve explicitly identified
media players. No new permission, host portal call or Bluetooth configuration
is needed.
