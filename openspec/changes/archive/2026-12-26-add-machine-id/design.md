# Design

## Context

The plain sandbox exposes host /etc. A layered sandbox also exposes /var, where D-Bus may keep its own machine ID.

## Goals / Non-Goals

Implement the CLI selection and preserve it in profiles and launchers (D1).
Boot IDs, hardware identifiers, alternate host aliases and responses from external services are out of scope.

## Approach

Use the normalized option for command serialization and sandbox matching (D2).
A standalone script prints a kernel UUID in machine ID format. Save its output once per profile (D3).
After join selection, a starting owner resolves `random` using a Linux UUID
and binds read-only memory files over the machine ID locations. Validate
the layered mountpoints, including the conventional D-Bus link to
`/etc/machine-id`. The generated value for `random` stays in memory.
Update README.md and ARCHITECTURE.md with these semantics.

## Risks / Trade-offs

A layout that would redirect the override needs a clear startup failure. Machine identity files cover one source of host information.
