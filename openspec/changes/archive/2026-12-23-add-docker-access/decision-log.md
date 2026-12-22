# Decision log

## D1 (2026-12-23) — Map bind sources on the socket

- **Status:** accepted
- **Decided by:** user
- **Question:** Where should `-a docker` translate volume paths?
- **Decision:** "We have to proxy the docker.sock protocol and make mapping in it"
- **Alternatives:** A wrapper around the Docker executable misses renamed clients and clients that issue HTTP requests.
- **Consequences:** Every client using the granted endpoint sees the same mapping. Sandpad owns the proxy for the lifetime of the sandbox.

## D2 (2026-12-23) — Resolve host directories from the launch configuration

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** Which directories have a host representation?
- **Decision:** Map the private home and explicit binds including aliases. Preserve read-only access. Reject unmapped paths, parent traversal and symlinks inside mapped directories.
- **Alternatives:** Passing unmatched names through can select unrelated host data. A daemon on a remote machine has a different filesystem.
- **Consequences:** Clients use absolute paths on a local Unix endpoint. Private temporary files and arbitrary system paths cannot be used as bind sources.

## D3 (2026-12-23) — General daemon access for trusted boxes

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** Does protocol-level mapping restrict the Docker operations available to untrusted clients?
- **Decision:** Treat the grant as trusted daemon access. Forward other API operations, including streaming and upgrades. Limit edited JSON to 4 MiB, reject volume driver options that can carry host paths, and reject explicit binds that expose the selected socket.
- **Alternatives:** An authorization broker needs a separate contract for allowed operations, ownership, privilege, network access and volume isolation. Passing raw socket access into the box would bypass translation.
- **Consequences:** Warn in the help, editor and README. Clients still have powerful host access and cannot be treated as isolated. The test daemon has no access to the user's containers.
