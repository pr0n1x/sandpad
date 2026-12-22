# Design

## Context

A script can locate its project by the symlink used to run it and its
helpers by its canonical path. The launcher resolves the app before the
sandbox changes working directory.

## Goals / Non-Goals

Preserve relative script links within shared projects. Keep shell arguments,
box permissions, standalone file binds and project files unchanged.

## Approach

Choose the invocation path during app lookup (D1). For relative executables
in shared directories use an absolute link path when the target is also
shared. Use the same selection for fresh and joined runs. Confirm that
parent traversal through symlinks still selects the correct executable.

## Risks / Trade-offs

A link or target may be hidden in the box. In that case the existing
resolved path keeps a relative executable reachable.
