# Proposal

## Why

A project can expose a script through a symlink. Resolving a relative
executable to its target changes the directory the script derives from
`$0`. This affects project wrappers such as `./stack/compose --env`.

## What Changes

- Preserve a relative executable's invocation path when the link and
  target are available in shared project directories.
- Document script lookup in README.md and ARCHITECTURE.md.

## Capabilities

### New Capabilities

- `app-launch` covers the name used to execute a shared application.

### Modified Capabilities

None.

## Impact

Launcher executable selection, tests and documentation. No additional
mounts or permissions are required.
