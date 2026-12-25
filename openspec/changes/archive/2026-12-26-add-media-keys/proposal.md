# Proposal

## Why

Firefox accepts PlayPause on the sandbox's private session bus, but KDE can
only discover players on the host bus. This follows up on
[add-desktop-portal](../archive/2026-12-23-add-desktop-portal/proposal.md)
with a separate permission for desktop media controls.

## What Changes

- Add `-a mediactl` to the launcher, profiles and launcher editor. Keep it off by default.
- Let the desktop discover sandbox players, observe playback state and send
  Play, Pause and PlayPause. Leave player selection to the desktop.
- Keep media metadata private and preserve isolation between session buses.
- Document the grant and Firefox example in README.md and the bridge
  lifetime in ARCHITECTURE.md.

## Capabilities

### New Capabilities

- `media-controls` covers desktop discovery and playback commands for sandbox players.

### Modified Capabilities

## Impact

The launcher owns the bridge for all commands sharing a sandbox. The change
touches CLI serialization, sandbox matching, private bus setup, sandpad-ui
and integration tests. It uses the existing dbus-daemon and zbus dependencies.
