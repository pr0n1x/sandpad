# Proposal

## Why

Command-line tools and AI harnesses currently receive host desktop resources
on every launch. The [MPRIS identity change](../archive/2026-12-26-use-desktop-id-for-mpris/)
also makes a desktop filename necessary for callers that already have an ID.

## What Changes

- **BREAKING** Make Wayland, GPU, audio and appearance opt-in, individually
  or together with `-a desktop`. Share permission dependencies across the
  launcher and editor. Match running sandboxes by effective access.
- **BREAKING** Replace `--desktop` and profile key `desktop` with
  `--app-id` and `app-id`. Accept an ID, desktop filename, path or local file URI.
- Update README.md and ARCHITECTURE.md with the interface, mount policy,
  identity resolution and matching rules.

## Capabilities

### New Capabilities
- `desktop-access` covers explicit mounts and permission implications.

### Modified Capabilities
- `app-launch` accepts direct and file-derived identities.
- `desktop-portal` registers the effective application ID.
- `media-controls` uses that ID for MPRIS players.
- `wayland-dnd` implies Wayland through the translation relay.

## Impact

The CLI, profile reader and writer, editor, desktop actions and sandbox
registry are affected. Version 0.8.0 callers must update graphical launch
commands and restart incompatible running sandboxes. No new dependencies.
