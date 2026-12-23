# Design

## Context

The launcher builds a private session bus inside bubblewrap. Joined commands
enter existing namespaces. With `-Z` even the first command joins. The
private bus currently allows eavesdropping. The host cannot trust a caller's
description of its identity or a filename supplied by an app.

## Goals / Non-Goals

Preserve application hand-off while mediating the two capture interfaces.
Exclude generic portal access, RemoteDesktop, host bus mounts, granting
control of input devices and Wayland file transfer (D1, D2).

## Approach

### Policy and lifetime (D2, D9–D12, D18–D20)

Normalize grants to a screenshot level and a screencast level in the launcher,
profile serializer, editor and shape builder. Unknown modifiers are invalid.
Have the sandbox owner start a bridge with a local readiness handshake before
releasing any app or accepting joins. Guard the bridge through shutdown,
including startup failures, daemon teardown and signals. Keep the ungranted
launch path unchanged.

Keep a private session bus with a reserved portal endpoint. Restrict monitoring,
eavesdropping, replacement of the service and impersonation on that path.
Authenticate the private bus and its service owner during setup. Allowlist
methods, options, signatures, properties and descriptors. Translate request
and session paths in both directions, including early signals, using private
unique sender plus object path. Unicast responses, cancellation and closed
signals to the right owner. Only OpenPipeWireRemote returns a stream descriptor.

### Attribution and connections (D3–D5, D15–D21)

Capture the absolute executable spelling between `which` and `app_path`,
preserving symlinks. Use disjoint keys for it and an explicit desktop ID.
Keep a host-owned association from each launch to its descendants, including
joined and detached commands. Record the launch before exec and bind private
senders to that record using kernel-backed process identity. Test reparenting
and PID reuse before integrating the bridge. If attribution cannot be
established, refuse the affected request. Never accept identity from a
method parameter or a mutable environment variable.

Prepare one transient systemd user scope per invocation before namespace
entry. Register the unique scope with the sandbox owner over a host-only
control path. Read ProcessFD from GetConnectionCredentials for the actual
private sender and look up its unified cgroup through host procfs. Verify
the same process descriptor around the lookup. Keep the scope hierarchy
read-only in the sandbox. Retire registrations when their scopes disappear,
independently of transient token state. The owner records joiners
through an abstract Unix socket in the host network namespace. The bus
uses the app's numeric UID for EXTERNAL authentication (D22).

Open host bus connections on first use, scoped by zygote and identity. Call
Registry.Register only for explicit IDs and before other portal calls.
Discard failed connections. On host loss fail pending requests, invalidate
dead handles and transient state and reconnect on later demand.

### Session handling (D12–D17, D24)

Track active requests and sessions by private client independently of host
connection lifetime. Relay CreateSession, SelectSources, Start and
OpenPipeWireRemote and handle Request.Close and Session.Close. On disconnect
cancel outstanding work and close that client's live sessions. Keep the
host peer needed for transient restoration across private client restarts.
Watch service ownership across idle periods. Serialize each session's calls
on its own worker. Accept only one connected Unix stream socket from the
pinned peer for OpenPipeWireRemote.

Cap transient requests to mode 1. Track issued tokens in memory per identity,
reserve a token during use, consume it and record only the replacement
returned by the host. Strip unknown tokens in transient mode. Let the host
enforce persistent restoration for explicit persistent grants. Keep tokens
out of logs, profiles and registry entries.

### Screenshots (D6–D11, D20, D23)

Check interactive before forwarding. PickColor has no file handling.
Only accept a successful matching host reply with a local regular file.
Use the effective mount view, including read-only mappings, aliases and
overlapping binds. Verify that a proposed mapping reaches the same readable
file. Otherwise mirror home and /tmp paths in their private roots. For
other paths parse only the pictures value from user-dirs.dirs as data,
constrain translated paths to the private home and append Screenshots.

Use directory descriptors rooted at the selected private destination and
refuse escapes, unsafe overmounts and symlink races. Stage an unnamed private file
and publish with no replacement, retrying numbered siblings before the
extension. Clean up failed copies, preserve the original and return a
properly escaped URI only after success.

## Risks / Trade-offs

- A shared bus exposes sensitive responses if left permissive. Test attempted
  observation, handle theft and service replacement before enabling grants.
- A desktop ID labels a request. It cannot authenticate an executable.
  Shared homes and invocation paths can also span multiple applications.
- The interactive flag is a protocol hint. Sandpad enforces which requests
  can reach the host. The desktop controls the dialog and capture policy.
- Loss of a host connection can end transient restoration early. A later
  request must recover through fresh selection.
