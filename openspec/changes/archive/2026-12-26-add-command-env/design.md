# Design

## Context

The launcher builds bubblewrap arguments for a new sandbox and applies command settings separately on joins. Profiles and desktop entries reuse the CLI parser.

## Goals / Non-Goals

Support per-command assignments in both launch paths and preserve them when saving settings (D1).
Changing inherited environment policy, secret storage, new editor controls and distributing a Claude preset are outside the change.

## Approach

Parse assignments into name and value pairs. Resolve repeats and profile defaults by name, validate the effective time zone and serialize an inline TOML table (D2). Preserve the pairs separately from the desktop entry's host environment prefix. Apply literal assignments through /usr/bin/env after the startup wrappers on fresh runs and through the existing environment edits for joins, including daemon and detached launches. Document use in README.md and the launch sequence in ARCHITECTURE.md.

## Risks / Trade-offs

Command lines, desktop entries and profile previews can expose values. Document this and keep user credentials out of examples.
