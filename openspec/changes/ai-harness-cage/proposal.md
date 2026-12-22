# Proposal

## Why

Captured by the user on 2026-12-11 as a feature list under this name. A
box that an AI harness works in — the "cage" — should be able to look
like a machine somewhere else: its own time zone, and its own way out to
the network. Today a sandbox shows the host's time zone, and under `-n`
its default route is the first interface's, which has to be one the host
itself can route through.

## What Changes

Users configure the time zone, routing, gateway mapping and DNS through
individual options. A dedicated AI harness preset is outside this change.

- **`--timezone ZONE`** and **`--tz ZONE`** set the time zone for this
  run. Omit the option to inherit the host's time zone. The override
  leaves no persistent changes on the host or in the box.
- Accept installed zoneinfo identifiers, including aliases. Reject
  arbitrary paths, numeric offsets and POSIX time zone expressions.
  Report an unknown zone and stop before the app starts.
- Preserve the exact supplied identifier in `TZ` and in a memory-backed
  `/etc/timezone`, even if the host lacks that file. Inside the sandbox,
  `/etc/localtime` is a symlink to `/usr/share/zoneinfo/ZONE`.
- Include the exact identifier in the sandbox shape used for the default
  zygote ID. The two option spellings are equivalent. Distinct zone names
  such as `US/Eastern` and `America/New_York` select separate sandboxes.
  A run using `-z ID` with a different time zone setting fails with the
  existing shape mismatch error.
- **`--ip-route GATEWAY`** sets the sandbox's IPv4 default route through
  the first `-n=IFACE`. **`--ip6-route GATEWAY`** does the same for IPv6.
  Using `--ip6-route` without `-6` is a usage error. Each option takes a
  gateway address alone. For each family whose option is omitted, keep
  the inherited routes, even if there is no default route.
- Treat the supplied gateway as directly reachable (`onlink`), preserving
  the interface address and prefix even for a tunnel with a `/32` and a
  gateway outside its subnet. A tunnel with `Table = off` can carry the
  sandbox's default route without adding a fallback route on the host.
  Leave the host's routing tables and policy rules untouched.
- If any requested default route cannot be installed, report the error
  and stop before the app starts, just as for an unknown `-n=IFACE`.
  Never fall back to an inherited route on failure.
- **BREAKING** Pin outbound sockets for every named interface to the
  corresponding host interface. Further interfaces keep their non-default
  routes. The first interface alone owns the sandbox's default routes.
- **`--no-map-gw`** disables pasta's translation of the gateway address
  to the host's loopback address. The gateway still routes traffic to
  other destinations. The flag works independently of both route options.
  Omitting it preserves pasta's default mapping behaviour.
- **`--dns inherit`** is the default when `--dns` is omitted. Plain
  `-n` uses the host resolver. With `-n=IFACE`, sandpad looks up DNS
  servers for the first interface only, using `resolvectl dns IFACE`
  and then `nmcli` for that interface if the first lookup yields no
  addresses. If it finds no usable server, sandpad warns and starts
  the sandbox with system DNS disabled.
- **`--dns ADDR[,ADDR...]`** uses only the listed servers.
  **`--dns none`** disables system DNS without a warning.
- **BREAKING** With a pinned first interface, the sandbox's system DNS
  queries must leave through that interface alone, even with further
  `-n=IFACE` options. This applies to inherited and explicit servers.
  If resolution fails, it must never fall back to the host resolver
  or another interface. Test both modes with one and multiple interfaces,
  including the case where the first interface has no DNS servers.
- README.md documents the options. ARCHITECTURE.md explains how sandpad
  presents the time zone and matches joining runs. Its "Network (`-n`)"
  section covers default routes, outbound socket pinning, gateway
  mapping and DNS on the first interface.

## Network experiments

- With a WireGuard-type tunnel, the host must configure the peer's
  allowed IPs to cover the intended destinations. An empty list prevents
  traffic even when the sandbox has a default route. A diagnostic for
  that failure should point to the host configuration.
- DNS, tried on 2026-12-12 on the same tunnel: with pasta pinned to it
  and its forwarder pointed at a server (`--dns-forward`, `--dns-host`),
  a server that answers with the asker's address saw the tunnel's public
  address, for a lookup through the forwarder and for one sent directly;
  the host asking the same server was seen at its own address. IPv6
  under `-6` was not tried.
- Tried on 2026-12-12, DNS by host configuration: `DNS =` in the
  tunnel's `awg-quick` config registers its servers with systemd-resolved
  as the default for every name, and the host's own lookups then went
  through the tunnel. With the servers kept on the link but the link
  taken out of the host's use (`resolvectl dns IFACE ADDR`, `resolvectl
  default-route IFACE no`, no domain), the host resolved through its own
  link again, and sandpad 0.4.0 with `-n=IFACE`, unmodified, found the
  server, resolved names inside, and the resolver saw the query coming
  from the tunnel's address.

## Background

- The goal, as the user put it on 2026-12-12: "I want to test untrustest
  AI harnesses in that kind of cave", and of the two aims — keeping the
  harness off the host, keeping its traffic on one interface — "it could
  touch by default. More important the traffic should go only through
  chosen interface".
- Renamed on 2026-12-15 from `ai-harness-cave` to `ai-harness-cage` at
  the user's word; the quote above keeps the user's original wording.

## Capabilities

### New Capabilities

- `sandbox-timezone` covers time zone selection, validation, the
  environment and files visible to apps, and sandbox identity.
- `sandbox-routing` covers default gateways, interface pinning, route
  setup failures and preservation of host routing.
- `sandbox-dns` covers resolver selection, disabling system DNS and
  keeping lookups on the pinned interface.
- `gateway-mapping` covers whether the gateway address maps to host
  loopback for connections from the sandbox.

### Modified Capabilities


## Impact

`crates/sandpad/src/cli.rs`, `lib.rs`, `net.rs`; `sandpad-ui`, which
reads and writes the options through `sandpad::cli`; README.md,
ARCHITECTURE.md.
