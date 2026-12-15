# Proposal

## Why

Captured by the user on 2026-12-11 as a feature list under this name. A
box that an AI harness works in — the "cage" — should be able to look
like a machine somewhere else: its own time zone, and its own way out to
the network. Today a sandbox shows the host's time zone, and under `-n`
its default route is the first interface's, which has to be one the host
itself can route through.

## What Changes

- **`--timezone ZONE`, `--tz ZONE`**: the time zone the sandbox shows,
  whatever the host's is.
- **`--ip-route …`**: a route of the user's choosing inside the sandbox.
  The case it is for: a WireGuard connection that has no default route on
  the host becomes the main route in the box.
- **`--dns ADDR[,ADDR]` or `--dns none`** (added by the user on
  2026-12-12: "we can't avoid it. let's also implement it"): the servers
  the sandbox asks, in place of those sandpad finds for the interface;
  `none` for no resolver inside. Without the option DNS is chosen as it
  is today.
- **No lookup leaves outside the tunnel** when the first interface is
  pinned and `--dns` names the servers — the user: "this is extremely
  important property". A requirement with its own test, and it holds
  with further interfaces too, where today lookups go to the host's
  resolver. With no server known, names do not resolve: there is no
  fallback to the host's resolver.
- README.md documents the options; ARCHITECTURE.md ("Network (`-n`)")
  says how a custom route is set up.

## Open questions, for the design

- Time zone: is it a property of the run or of the box (remembered in the
  box, so every later run of it shows the same)? What a joining run does
  with a different `--tz` than the running sandbox's. Which of `TZ`,
  `/etc/localtime` and `/etc/timezone` the sandbox gets.
- Route: the syntax of `--ip-route` (an interface alone, or destination
  and interface as `ip route` takes them; repeatable?). How it relates to
  `-n=IFACE`, whose first interface already owns the default route and
  has its sockets pinned to it — whether `-n=wg0` alone covers the
  WireGuard case, and if not, what is missing. Which DNS servers the
  sandbox asks once its default route is the tunnel.
- Tried on a WireGuard-type tunnel that has an address (`/32`) and no
  route on the host, whose peer accepts every destination (allowed IPs
  `0.0.0.0/0`, set without a route): `-n=IFACE` mirrors the interface
  inside with its address, no route at all and no DNS server, so nothing
  is reachable — it does not cover the case. pasta pinned to the
  interface and given an address, a prefix and a gateway (`-a`, `-n`,
  `-g`) puts a default route inside, and traffic then leaves with the
  tunnel's public address while the host's own routing stays as it was.
  So the option has to supply what pasta cannot copy from the host: the
  gateway (and a prefix that makes it on-link), and the DNS servers. A
  tunnel whose peer has no allowed IPs refuses every packet; that is the
  host's to configure and needs root, and the option cannot do it — the
  failure should be said in a way that points there.
- DNS, tried on 2026-12-12 on the same tunnel: with pasta pinned to it
  and its forwarder pointed at a server (`--dns-forward`, `--dns-host`),
  a server that answers with the asker's address saw the tunnel's public
  address, for a lookup through the forwarder and for one sent directly;
  the host asking the same server was seen at its own address. The
  host's resolver was not reachable from inside at the gateway address
  (it listens on 127.0.0.53, which the gateway mapping does not reach),
  but other services on the host's 127.0.0.1 are, unless pasta is given
  `--no-map-gw`: whether a tunnel-only box keeps that mapping. IPv6
  under `-6` was not tried.
- The goal, as the user put it on 2026-12-12: "I want to test untrustest
  AI harnesses in that kind of cave", and of the two aims — keeping the
  harness off the host, keeping its traffic on one interface — "it could
  touch by default. More important the traffic should go only through
  chosen interface".
- Tried on 2026-12-12: with a default route through the tunnel in the
  host's main table at a high metric (`ip route add default dev IFACE
  metric 4000`; in an `awg-quick` config `Table = off` and that route in
  `PostUp`), the host's own routing is unchanged and sandpad 0.4.0 with
  `-n=IFACE`, unmodified, has the default route inside and leaves with
  the tunnel's address. Only DNS is then missing. So the tunnel case can
  be met by host configuration alone, and whether sandpad should also
  make up the route when the host has none is a choice, not a need.
- Tried on 2026-12-12, DNS by host configuration: `DNS =` in the
  tunnel's `awg-quick` config registers its servers with systemd-resolved
  as the default for every name, and the host's own lookups then went
  through the tunnel. With the servers kept on the link but the link
  taken out of the host's use (`resolvectl dns IFACE ADDR`, `resolvectl
  default-route IFACE no`, no domain), the host resolved through its own
  link again, and sandpad 0.4.0 with `-n=IFACE`, unmodified, found the
  server, resolved names inside, and the resolver saw the query coming
  from the tunnel's address. With the route above, the whole tunnel case
  then works on 0.4.0 with no change to sandpad: `--dns` is for an
  interface the user cannot or will not configure so.
- Decided by the user on 2026-12-12, after that result: "I really want
  to prevent host from running traffic via vpnina101 even as fallback".
  A default route in the host's main table, at any metric, is such a
  fallback, so the route cannot come from the host: sandpad has to make
  the default route inside the box when the host has none through the
  first `-n=IFACE`. Not yet tried through sandpad; by hand with pasta it
  worked (above).
- Renamed on 2026-12-15 from `ai-harness-cave` to `ai-harness-cage` at
  the user's word; the quote above keeps the user's original wording.
- Whether the name stands for more than these two options: a preset for
  running a harness, or only the list.

## Capabilities

### New Capabilities

### Modified Capabilities


## Impact

`crates/sandpad/src/cli.rs`, `lib.rs`, `net.rs`; `sandpad-ui`, which
reads and writes the options through `sandpad::cli`; README.md,
ARCHITECTURE.md.
