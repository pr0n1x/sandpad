# Design

## Context

The launcher builds a bubblewrap argument list before checking the registry.
A joining command replays environment edits. A new networked sandbox waits
on a pipe until the owner has configured its namespaces. The editor reads
and writes the same CLI options. See proposal.md for the scope.

## Goals / Non-Goals

**Goals**

Keep all decisions about the sandbox's identity available before the join
lookup. Install requested routing before releasing any app or keeper. Keep
the host's configuration intact.

**Non-Goals**

No harness preset or profile storage (D19), arbitrary route table editing,
changes to tunnel peers, or filtering of application-level DNS protocols.
Disabling gateway translation alone does not isolate all host services (D5).

## Approach

### Arguments, identity and launchers

Extend Cli and its serializer with independent options. Validate combinations
at parse time and resolve installed zone names at run time. Include the
normalized route and DNS options, the mapping flag and the exact zone name
in the shape. Omission and explicit inheritance have the same DNS identity.
Keep the editor draft, preview, save and test launch on the shared argument
path (D4, D10, D12, D13, D18, D20).

### Time zone

Validate path components and the installed zoneinfo data, retaining the
original spelling. Overlay the selected /etc view with a per-run directory
under the runtime directory. Supply the absolute localtime link and a
timezone mountpoint there. Use a read-only memory bind for the name and
a TZ environment edit that joining commands also receive. Carry cleanup
through failed starts, early joins and daemon ownership (D13–D18, D22).
Layered boxes get a private fuse-overlayfs mount. Check the effective
link and mountpoint before starting, keeping the writable upper (D25).

### Sandbox routing

Keep pasta's address configuration. Supply per-family outbound pins on
every named interface and the mapping switch on every instance. Set the
gateway alias explicitly for custom routes when mapping is enabled (D5, D9).
Inside the held network namespace remove defaults from secondary links,
replace only requested primary defaults with directly reachable gateways
and leave prefixes intact. Run route commands as argument vectors through
nsenter. Propagate setup failures through the existing child guard before
releasing the pipe (D6–D12). Validate that the requested address family
exists on the selected link. Use a temporary link-local router for
global-only IPv6 tunnels and restore the primary's inherited defaults
when no IPv6 gateway was requested (D24).

### Resolver policy

Plain inherited networking keeps pasta's host forwarder. Discover addresses
only for the pinned primary on inheritance. Filter unavailable families and
unusable local addresses. Supply ordered addresses for explicit or link DNS,
and an empty resolver file for disabled or unavailable DNS. Disable automatic
host DNS selection in these modes. Protect selected DNS destinations against
secondary routes before starting the app (D1–D4, D21). Keep port forwarding
on the first instance. Preserve the existing failure-reporting rules for the
resolver pipe. A failed route installation is a confinement error.
For a mapped gateway that also serves DNS, publish a dedicated alias
targeting that gateway (D23). Check the resolver path against the
effective box layer before binding the file (D25).

## Risks / Trade-offs

- A gateway can also serve DNS. Verify DNS destinations separately from
  gateway mapping and test opt-out with and without a custom gateway.
- The effective /etc can be a box layer. Verify the symlink, ownership,
  memory file and cleanup against both physical and layered layouts.
- A successful route installation says nothing about a peer's allowed IPs.
  Verify actual traffic in an isolated test network where possible.
- IPv6 can be disabled or absent. Exercise unavailable-family failure and
  dual-stack success separately.

## Migration Plan

Document the changed secondary interface and DNS behaviour in README.md.
Update ARCHITECTURE.md with startup, identity and cleanup. Remove the phase
from PLAN.md on completion. Restart existing sandboxes to adopt the new
policy. Before reverting to a previous binary remove unsupported options
from saved launchers.
