# Design

## Context

The launcher and desktop editor share the CLI parser. The editor must
be able to open launchers even when their host resources are absent.

## Goals / Non-Goals

**Goals** include explicit selection, CLI precedence, informed consent
to writes, and the same sandbox identity as equivalent direct options.
**Non-Goals** include automatic profile selection, recursive profiles,
shell evaluation, and rewriting existing desktop files.

## Approach

Parse the launcher options separately from the command. Reserve -a
for grants (D1, D3, D5). Preserve profile names and explicit overrides in
the editor. Resolve the profile at run time, then validate the resulting
options and pass those through the existing startup and join paths (D4).

Read the selected top-level TOML table (D2, D6, D7, D8). Use named
fields with string and boolean values. For allow, accept an array of
individual permission names or a comma-separated string. Emit an array
in the preview and on disk. Map known keys to options and
reject unknown keys, incorrect types, actions and commands.
Overlay CLI values, respecting repeated option order, before checking
dependencies such as a DNS override requiring a network.

For saves, show the target and the resulting TOML table,
and request affirmative input. Check for changes to the file during the
prompt. Write a private temporary file in the same directory and rename
it over the target. Preserve unrelated entries and their comments.

## Risks / Trade-offs

Profile edits can broaden access for later runs. Keep the path on the
host and require confirmation even on first creation. A command once
using -p for grants will select a profile and must be updated (D1).
Test declined saves, malformed data and command boundaries.
