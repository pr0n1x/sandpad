# Design

## Context

The launcher builds mounts and a reuse key after resolving profile defaults.
The editor shares the CLI parser but maintains its own capture checkbox rules.

## Goals / Non-Goals

**Goals** include explicit desktop resources, common grant resolution and
identity from either application IDs or desktop locations.

**Non-Goals** include changing USB hotplug access, filtering the entire
environment, changing portal policy or inferring permissions from an app.

## Approach

- D1, D3. Map each permission to its direct implications in the launcher
  library. Resolve transitively after profile overrides. Expose implied
  grants to the editor and keep explicit choices on save. Preserve the
  canonical strongest capture grant per family.
- D1, D4. Gate GPU, toolkit and runtime binds separately. The DnD relay
  provides Wayland when selected. Include resolved desktop access and the
  active Wayland endpoint in the sandbox shape. Apply connection variable
  edits to both new and joined commands before command overrides.
- D2. Validate direct IDs with the same filename-stem rules as derived IDs.
  Resolve local desktop filenames, paths and file URIs after profile
  overrides and field expansion. Use the resulting ID for portal and
  media registration. Preserve the input form when saving.

## Risks / Trade-offs

USB still exposes all host device nodes allowed by host permissions. A
user bind can independently expose a resource. Existing desktop entries
need updated actions and named sandboxes may require a restart.
