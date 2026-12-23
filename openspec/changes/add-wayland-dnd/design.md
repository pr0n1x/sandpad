# Design

## Context

The launcher currently binds the host Wayland socket directly. Each
sandbox has its own home, a private runtime directory and ordered mounts.
Clients exchange URI lists over file descriptors during drag and drop.

## Goals / Non-Goals

Preserve the selected files, requested action and existing reachability.
Exclude X11 and XWayland translation, clipboard conversion, automatic file
imports and generic portal access (D1–D3).

## Approach

### Lifecycle and protocol (D2, D6, D7)

Include the effective grant in the sandbox shape. For a participating
sandbox, have the owner provide a relay socket at the expected Wayland
display path. Establish readiness before launching clients, handle joined
runs on the same socket, and shut down workers and descriptors on exit.
Keep the direct socket for ordinary runs. Match the display path and
ordered binds on participating joins. Track FD-bearing protocols by their
XML signatures and bound the relay to 256 clients and 32 transfers.

Use protocol-aware relay state for each connection. Track object creation,
destruction and reuse, offers, sources, drag versus selection, versions,
advertised MIME types and negotiated actions. Preserve ordering, descriptor
ownership and unrelated extension traffic. Interpose a bounded pipe only
for file drag data. Test compositor extension compatibility before exposing
the grant. Preserve clipboard transfers even when they use text/uri-list.

### Path correspondence (D3, D6, D7)

Translate outbound paths to host backing paths and inbound paths to the
destination's view. Two participating relays compose through host paths.
Use the effective view of the box home and explicit binds, resolve aliases
with mount precedence and check final object identity and readability.
Preserve directory and link semantics. Reject unrepresentable or ambiguous
mappings, malformed local URIs and escapes. Decode once, validate the entire
list before releasing it, preserve order and re-encode paths. Keep unrelated
non-file drags native.

### Transfer outcome (D4–D7)

Track the selected action through negotiation. Withhold moves until the
relay can validate each item's write access and parent permissions in
the two mapped views. Apply each view's effective read-only restrictions.
The receiving app owns the final directory check and performs the file
operation. Propagate successful completion only after a valid transfer
and destination success. On uncertainty, cancellation or failed validation,
reject the transfer and withhold successful move completion. Never perform
a source deletion in Sandpad. Check both live roots through pinned file
descriptors. Bound each transfer to 10 seconds, 1 MiB and 1,024 lines.
For a read-only selection require a copy-only source or a dropped copy.

## Risks / Trade-offs

- The [Wayland data offer protocol](https://wayland.freedesktop.org/docs/html/apa.html#protocol-spec-wl_data_offer)
  exposes a MIME type and descriptor. It does not disclose the final save
  directory. D5 specifies the proposed boundary for review.
- A client can request data before drop, request multiple formats or change
  actions. Test early reads, late move selection and cancellation. Treat
  unverified move completion as a failure.
- URI translation cannot freeze filesystem paths until a receiver opens
  them. Maintain mount isolation and document the limit of path checks.
- Unbounded or stalled transfers could freeze input. Keep data handling
  off the protocol forwarding path and cancel pending work on disconnect.
