# Design

## Context

The launcher already searches /usr/libexec/sandpad. The editor uses a
desktop entry, an SVG icon and a script for drawing badges.

## Goals / Non-Goals

**Goals** include installable binaries, a source package suitable for
Launchpad and an explicit publication step.

**Non-Goals** include distro archive sponsorship, changes to confinement
and automatic publication from a local build.

## Approach

Use debhelper to install three packages with the standard runtime
dependency scan (D1). Stage the tagged source and vendored crates outside
the checkout. Build from the prepared source package with frozen Cargo
resolution. Document the source signing and upload steps separately (D2, D3).

## Risks / Trade-offs

A newer dependency can require a newer Rust compiler. Check a rebuild
with the target series toolchain before upload. Keep the original source
archive for subsequent packaging revisions.
