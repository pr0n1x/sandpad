# Proposal

## Why

Sandpad users on Ubuntu should be able to install the launcher, helpers
and editor through APT and get updates from a personal package archive.

## What Changes

- Build Debian binary packages and a source upload for Launchpad.
- Document the build, installation and publication steps in README.md
  and debian/README.source. Keep signing and uploading explicit.

## Capabilities

### New Capabilities

- `debian-packages` covers installation layout and offline rebuilds.

### Modified Capabilities

None.

## Impact

New Debian packaging and build recipes. No sandbox or application changes.
