# app-launch Specification

## Purpose

Let a project script locate the project through the name used to launch it.

## Requirements

### Requirement: Shared executable symlinks

Sandpad SHALL preserve the invocation path of a relative executable symlink
when the link and its target are both available through explicit directory
binds.

#### Scenario: Direct project wrapper

- **WHEN** a caller launches `./stack/compose` under `-W` and that link points to `context/compose` within the project
- **THEN** the script sees `stack/compose` in its invocation path and can follow the link to `stack/context/compose`

#### Scenario: Link outside the shared tree

- **WHEN** a relative executable link is hidden by the private home and its target is shared
- **THEN** the target remains executable without exposing the link's directory
