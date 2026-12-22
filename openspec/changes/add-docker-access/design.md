# Design

## Context

A box has a different home at the same absolute path. Docker resolves bind
sources in the daemon's namespace. A launcher may join an existing sandbox.

## Goals

Give clients the standard Docker endpoint, map private and shared paths,
and keep the socket scoped to the sandbox that owns it.

## Non-Goals

Installing Docker, launching a daemon, remote contexts, reproducing nested
mounts under a parent bind, or changing the sandbox's network configuration.

## Approach

### Lifecycle (D1)

The Docker grant and selected local Unix endpoint participate in matching
sandboxes. The owner creates a private socket under the runtime directory
after the daemon fork. It binds that socket at `/run/docker.sock` and makes
`/var/run/docker.sock` available too. The owner handles concurrent HTTP/1
requests and removes the socket at shutdown. Clients need no executable changes.

### Mapping (D2)

Handle versioned and unversioned container create requests. Translate both
`HostConfig.Binds` and structured `HostConfig.Mounts`. Use the most specific
visible mapping, honor bind aliases, and force read-only on `-r`. Leave
container destinations and Docker volume names alone. Reject requests that
cannot be mapped before contacting the daemon.

## Risks / Trade-offs

Docker opens paths after translation. The sandbox and daemon can see different
mount trees, and source paths can change between validation and use. The proxy
cannot guarantee a snapshot of a directory tree.

### Trust and protocol scope (D3)

This grant assumes trusted clients. The launcher checks the local Unix
endpoint and rejects direct shares of that socket. The proxy buffers up to
4 MiB of uncompressed create JSON and refuses nonempty volume driver options.
Other Docker calls are relayed, including HTTP upgrades and streams. Docker
operations can affect host resources outside the mapped directories.
