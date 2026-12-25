# Design

## Context

The ordinary launcher starts dbus-daemon inside the sandbox. With capture
grants the owner prepares a private bus before releasing bwrap. The bus
also serves joined commands. In a disposable box the Firefox snap binary
registered `org.mpris.MediaPlayer2.firefox.instance_1_1` during playback.
A private PlayPause call changed Playing to Paused.

## Goals / Non-Goals

**Goals**

Support desktop selection among host and sandbox players across ordinary,
joined and daemon runs. Preserve private Firefox window handoff and the
capture portal's existing attribution rules.

**Non-Goals**

Keyboard grabs, desktop shortcut configuration, browser preferences,
track display, seeking, volume, playlists and opening URIs are outside scope.

## Approach

### Grants and startup

Per D5, include the effective `mediactl` grant in CLI serialization, profile
round trips, the editor and the sandbox shape. A named sandbox with
different grants refuses the join.

Per D3, separate managed session bus startup in `portal/bus.rs` and
`portal/mod.rs` from the capture endpoint. Either grant needs the owner
worker, runtime socket mount, matching environment and startup barrier
in `lib.rs` and `net.rs`. Only capture needs a systemd scope, launch
registration, portal reservation and ProcessFD verification. Keep peer
credential checks and root UID handling on the shared bus. Install the
private media listener before reporting readiness.

### Player lifetime

Per D4, subscribe to the bus daemon's ownership changes before listing
`org.mpris.MediaPlayer2.*` names. Reconcile current owners and retire
old registrations on loss or replacement. For each player, subscribe to
property changes from its unique owner at `/org/mpris/MediaPlayer2`
before reading the initial state. Refresh invalidated properties and
discard stale results. Publish the ready object on its own host session
connection under a generated `org.mpris.MediaPlayer2.sandpad.instance…`
name. Never replace a host owner. Close the connection on withdrawal.

### Public surface

Per D2, implement the [MPRIS root and Player interfaces](https://specifications.freedesktop.org/mpris/latest/)
with a generic Sandpad identity, empty metadata and conservative local
defaults. Read and validate PlaybackStatus, CanControl, CanPlay and CanPause.
Generate PropertiesChanged from validated state. Accept only the three
specified argument-free controls for forwarding. Construct fresh calls
to the pinned owner and translate errors locally. Keep host and private
messages, file descriptors and caller identities on their respective buses.

## Risks / Trade-offs

- A player may stall or churn registrations → bound concurrent publications,
  queues and call deadlines. Reconcile when capacity returns. Cancel retired
  work and ensure shutdown interrupts outstanding calls (D3, D4, D6).
- The host bus may be offline → retry publication with bounded backoff,
  reread active state and never replay playback commands (D3).
- A desktop may hide a generic player → verify discovery and real key
  routing on KDE with an ordinary player present (D2, D5).

## Migration Plan

Install the updated launcher and editor together. Add `mediactl` alongside
existing grants on each desktop action, then relaunch after closing the
old instance. Removing the grant and restarting restores private playback.
