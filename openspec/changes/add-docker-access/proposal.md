# Proposal

## Why

With the grants introduced by [add-profiles](../archive/2026-12-23-add-profiles/proposal.md),
a Docker client can be given a socket explicitly. Its bind sources then resolve
in the daemon's filesystem, so a project in the private home can select a
different directory on the host. Clients can issue HTTP requests directly.

## What Changes

- Add `-a docker` to the launcher, profiles and launcher editor.
- Put a per-sandbox Docker API proxy at the standard Unix socket. Translate
  container bind sources using the sandbox's private home and explicit binds.
- Document the grant and its trust limits in README.md and the server
  lifecycle and mapping rules in ARCHITECTURE.md.

## Capabilities

### New Capabilities

- `docker-access` covers the Docker grant and how bind sources reach the daemon.

### Modified Capabilities

None.

## Impact

The launcher owns a Unix listener and an HTTP/1 server while the sandbox
runs. Tests use an isolated stand-in daemon. No change to Docker installation,
daemon configuration or client binaries.
