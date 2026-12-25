# Design

## Context

`Cli::desktop_id` resolves launch metadata after profile selection. A
sandbox can serve multiple launches. Currently only the capture endpoint
owns the launch table and the listener for joined commands. Media players
are published by a separate task for each private registration.

## Goals / Non-Goals

**Goals**

Keep the desktop ID tied to the private owner through joins and host
reconnections. Support media control independently of capture.

**Non-Goals**

Changing Bluetooth or KDE selection, replacing bus names, reading launcher
files, sharing private metadata and changing sandbox matching are out of scope.

## Approach

### Attribution

Per D1 and D4, use the existing launch scope for capture and for commands
with both `mediactl` and an effective desktop ID. Prepare the launch
listener for every media sandbox, including an unnamed initial launch and
a daemon awaiting its first command. Keep the listener and table in the
shared worker. Reserve the private capture service only for capture grants.
Preserve the checks on joined launcher credentials and validate received IDs.

Per D4, factor the private bus credential lookup so media can use the
pinned unique owner. Match the process descriptor to the launch table
before exposing the player. Keep only a verified desktop ID with each
registration. A failed match uses the sandbox label. Retire the ID
with its owner, including when a waiting registration is withdrawn.
Capture requests retain their existing failure behavior.

### MPRIS root

Per D4 and D5, serve the validated stem as both root properties for
attributed players. Otherwise use the sandbox owner's label for Identity.
Choose the first usable final component of the effective zygote ID or
explicit box argument and format it as `Sandpad (name)`. Use `Sandpad`
when neither supplies a name. Ensure Get, GetAll and
introspection agree on whether DesktopEntry is present. Retain the same
attribution when republishing on a fresh host connection. Keep metadata
empty and preserve the generated name for each connection.

## Risks / Trade-offs

- A later join could relabel another player → bind attribution to owner
  lifetime and test handoff and replacement.
- Scope setup has systemd prerequisites → document them for explicit
  attribution and test generic media independently.
- A slow lookup could stall registration → bound it and keep shutdown
  and unrelated players responsive.

## Migration Plan

Per D6, list the grants that use `--desktop` in the option help. Document
`--desktop %k` in README.md for each launcher action, and the
shared attribution path in ARCHITECTURE.md. Relaunch the sandbox with
the updated binary. Omitting the option uses the sandbox label.
