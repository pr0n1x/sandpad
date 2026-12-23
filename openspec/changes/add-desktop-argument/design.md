# Design

## Context

The editor parses Exec using the launcher's public CLI. Its test runner
currently removes field codes before starting the process.

## Goals / Non-Goals

Support the desktop entry as launch metadata in both binaries. Portal
registration, new grants, file generation and changes to existing user
launchers are outside this change.

## Approach

- Keep the original value in Cli through parsing, profile inheritance
  and serialization (D1, D3). Resolve it after profile selection and
  before saving or running. Decode local file URIs once and take the
  desktop filename's stem, preserving the invocation name (D2).
- Give the editor an optional field. Substitute the draft target for
  standalone `%k` in the test argument vector, then use that vector for
  both the launch and the notification (D3).
- Keep both the location and ID out of the default join key and the
  named zygote's compatibility check. A second launcher can hand off to
  an existing application on the shared private bus (D4).
- Document the boundary in README.md and ARCHITECTURE.md (D2).

## Risks / Trade-offs

A valid name can refer to an uninstalled launcher. The ID alone provides
no assurance of the executable or desktop entry's authenticity.
