# Decision log

## D1 (2026-12-12) — Let the user supply DNS servers or disable system DNS

- **Status:** accepted
- **Decided by:** user
- **Question:** How can a sandbox use a tunnel whose DNS servers the
  host does not have configured?
- **Decision:** “we can't avoid it. let's also implement it”. Accept
  `--dns ADDR[,ADDR...]` to use only the listed servers and `--dns none`
  to disable system DNS.
- **Alternatives:** Configuring DNS on the host link works when the user
  controls the link. It also risks changing the host's own DNS routing
  and leaves no choice for a run that needs different servers.
- **Consequences:** The launcher and editor must preserve the user's
  choice. With a pinned interface, “this is extremely important property”
  referred to keeping lookups through the specified servers on that
  interface even when the sandbox has other routes.

## D2 (2026-12-18) — Keep inherited and explicit DNS on the first pinned interface

- **Status:** accepted
- **Decided by:** user
- **Question:** “hence it's potential leak for the box, right?” Should
  the first interface constrain DNS even when the user omits `--dns`
  or supplies further interfaces?
- **Decision:** “agree”. With a pinned first interface, system DNS queries
  may leave only through it, with no fallback to another interface or the
  host resolver.
- **Alternatives:** Delegating to the host resolver preserves the host's
  split DNS, but the host chooses its own upstream route. Leaving pasta's
  upstream unspecified also depends on the host's resolver configuration.
  In a control on `virbr0`, pasta targeted `127.0.0.53` even with the
  socket pinned. The query timed out, which establishes the attempted
  destination but does not demonstrate a leak.
- **Consequences:** The `sandbox-dns` tests must check where queries go
  with one and multiple interfaces, for inherited and explicit servers.
  A lookup failure alone cannot prove that no query escaped.

## D3 (2026-12-18) — Start with a warning when the pinned link has no usable DNS

- **Status:** accepted
- **Decided by:** user
- **Question:** “Should sandpad **refuse to start** if no DNS server is
  available, or **start with DNS disabled** and print a warning?”
- **Decision:** “ok.” If discovery finds no usable server for the pinned
  interface, warn and start the sandbox with system DNS disabled.
- **Alternatives:** Refusing to start would also prevent applications
  from using IP addresses directly. Falling back to the host violates D2.
- **Consequences:** Test that the app starts and that no DNS request
  reaches the host resolver. An explicit `--dns none` is intentional
  and produces no missing-server warning.

## D4 (2026-12-18) — Default to `--dns inherit`

- **Status:** accepted
- **Decided by:** user
- **Question:** “by default it will use that one the resolvectl has for
  a main interface, right?”
- **Decision:** “I would prefer it is explicit --dns inherit which is the
  default”. Omitting `--dns` and passing `--dns inherit` select the same
  resolver policy.
- **Alternatives:** The proposed name `auto` left the source of the
  servers implicit. The user chose `inherit` to name the default.
- **Consequences:** Plain `-n` inherits the host resolver. For a pinned
  first interface, use `resolvectl dns IFACE`, then `nmcli` on that same
  interface if the first command yields no addresses. Further interfaces
  never participate in discovery. D3 covers an empty result.

## D5 (2026-12-22) — Make gateway mapping optional with `--no-map-gw`

- **Status:** accepted
- **Decided by:** user
- **Question:** “So inside a box app could access to host's service using
  Gateway IP, right?” Should disabling that mapping be a separate option,
  and what should it be called?
- **Decision:** “ok add it and keep --no-map-gw name”. Keep pasta's default
  behaviour unless the user supplies `--no-map-gw`, independently of
  `--ip-route`.
- **Alternatives:** Always keeping the mapping gives the user no control
  over this path to host services. Disabling it by default or whenever
  a gateway is supplied ties host access to a routing choice. Names such
  as `--no-host-loopback` suggest a broader restriction than the flag
  provides. The pasta name identifies the specific translation.
- **Consequences:** With the flag, a connection addressed to the gateway
  keeps that destination. Traffic routed through the gateway continues
  to use it. Test the translated destination directly. In the IPv4
  control, an unpinned connection reached a service on `127.0.0.1` via
  the gateway. A pinned connection timed out both with and without the
  mapping, even though only the mapped case targeted host loopback.
  The flag alone cannot guarantee isolation from all host services.

## D6 (2026-12-22) — Install the tunnel default route only inside the sandbox

- **Status:** accepted
- **Decided by:** user
- **Question:** “Could we prevent this?” The concern was that the host
  could use the tunnel as a fallback. Should the restriction also cover
  host applications that explicitly bind to the tunnel?
- **Decision:** “A.” Keep the host's routes and policy rules untouched.
  Support a tunnel with `Table = off` while allowing explicit socket
  binding by sandpad and other host applications.
- **Alternatives:** On 2026-12-12, a host default route with metric 4000
  let sandpad 0.4.0 inherit the tunnel route. It still left a fallback
  on the host. The user said “I really want to prevent host from running
  traffic via vpnina101 even as fallback”. Restricting explicit binding
  to sandpad alone would require broader host isolation than requested.
- **Consequences:** Verify that a sandbox can use a tunnel that has no
  host default route and that host routes and rules stay unchanged.
  A host route installed independently remains the host's responsibility.

## D7 (2026-12-22) — Supply the gateway alone and preserve the interface prefix

- **Status:** accepted
- **Decided by:** user
- **Question:** “What if router and routee address space is not in the
  same space?” Should the user supply a gateway alone or also a prefix?
- **Decision:** “A”. Keep `--ip-route GATEWAY` for the IPv4 default route
  through the first pinned interface. Use `onlink` to preserve the
  interface address and prefix even for an off-subnet gateway.
- **Alternatives:** Dropping the option left no way to specify a gateway
  missing on the host. The earlier `GATEWAY/PREFIX` form and computing a
  shared prefix both change the connected subnet. General destination
  routes go beyond the requested default gateway.
- **Consequences:** Giving pasta an address, prefix and gateway by hand
  worked on the original tunnel. In a separate IPv4 test, pasta's
  automatic setup failed with `10.9.0.2/32` and gateway `192.0.2.1`.
  Installing the route with `onlink` in the temporary namespace let a
  query reach pasta's forwarder with the original `/32`. Verify the
  integrated launcher on a tunnel as well.

## D8 (2026-12-22) — Preserve inherited routes when a gateway is omitted

- **Status:** accepted
- **Decided by:** user
- **Question:** “If the primary interface has no default route on the
  host”, what should happen when `--ip-route` is omitted?
- **Decision:** “B”. Keep the existing routes for that address family,
  even when there is no default. Creating a missing default route
  requires the explicit gateway option.
- **Alternatives:** The initial preference for automatic creation would
  require guessing a gateway. Refusing to start would prevent runs that
  need only the routes already present.
- **Consequences:** Test omission separately from a requested route
  that fails. Supplying a gateway for one address family leaves the
  other family's inherited routing intact.

## D9 (2026-12-22) — Pin outbound sockets for every named interface

- **Status:** accepted
- **Decided by:** user
- **Question:** “How should the additional interface behave?” A sandbox
  may select a secondary interface for a more specific route.
- **Decision:** “I like B”. Bind each pasta instance's outbound sockets
  to its corresponding host interface for each enabled IP family.
- **Alternatives:** Unpinned secondary sockets follow host policy and
  can choose another interface after the sandbox copies the routes.
  Prohibiting secondary interfaces would remove useful subnet routes.
- **Consequences:** Keep non-default routes on the additional interfaces
  and default routes and system DNS on the first. Verify the actual
  egress interface when host routing would select a different one.

## D10 (2026-12-22) — Use separate IPv4 and IPv6 gateway options

- **Status:** accepted
- **Decided by:** user
- **Question:** “How should `--ip-route` support IPv6 when `-6` is enabled?”
- **Decision:** “7. it could be --ip6-route for IPv6, which is clearer”.
  Use `--ip-route GATEWAY` for IPv4 and `--ip6-route GATEWAY` for IPv6,
  one gateway per family.
- **Alternatives:** Repeating `--ip-route` or accepting a comma-separated
  pair leaves the family implicit. IPv4-only support would leave IPv6
  without an equivalent way to supply a gateway.
- **Consequences:** The launcher and editor must preserve both options
  independently. Verify IPv6 and dual-stack routing, including an
  off-subnet gateway. The experiment in D7 covered IPv4 only.

## D11 (2026-12-22) — Fail startup if any requested route cannot be installed

- **Status:** accepted
- **Decided by:** user
- **Question:** “If sandpad cannot establish an explicitly requested
  default route, what should happen?”
- **Decision:** “8. A. it should have the same strictness as -n for unknown
  net interface”. Report the error and exit unsuccessfully before the app
  starts if any requested route cannot be installed.
- **Alternatives:** A warning followed by startup or a fallback to an
  inherited route could send traffic over a path the user did not choose.
- **Consequences:** Test that the app never starts on a route setup error,
  including when one of two requested routes succeeds. This concerns
  route installation. A peer's allowed IPs still determine which
  destinations it accepts.

## D12 (2026-12-22) — Require explicit IPv6 activation for `--ip6-route`

- **Status:** accepted
- **Decided by:** user
- **Question:** “What should happen when `--ip6-route` is supplied without
  `-6`?”
- **Decision:** “A”. Reject the command as a usage error requiring `-6`.
- **Alternatives:** Automatically enabling IPv6 would make the gateway
  option change which address families the sandbox can use.
- **Consequences:** Validate the combination before setup. Test the
  usage error separately from the startup failure in D11.

## D13 (2026-12-22) — Select the time zone per run

- **Status:** accepted
- **Decided by:** user
- **Question:** “Should subsequent runs of the same box remember the time
  zone?”
- **Decision:** “A. We don't have a profile mechanics yet, hence it must be
  explicit argument encounted for default zygot id”. Both `--timezone ZONE`
  and `--tz ZONE` set the zone for this run. Omission inherits the host's
  time zone.
- **Alternatives:** Remembering the last choice in the box would introduce
  persistent settings before sandpad has profiles.
- **Consequences:** Include the option in the sandbox shape used for the
  default zygote ID. A named join with a different setting reports the
  existing shape mismatch. Leave the host and box unchanged after the run.

## D14 (2026-12-22) — Present the selected zone through all three interfaces

- **Status:** accepted
- **Decided by:** user
- **Question:** “How should the time zone be presented inside the sandbox?”
- **Decision:** “C. I suppose it's possible to bind from memory”. Set
  `TZ`, supply the zone name in a memory-backed `/etc/timezone` and make
  `/etc/localtime` refer to the same zone.
- **Alternatives:** Setting only `TZ` leaves file readers seeing the host
  setting. Overriding only the files and clearing `TZ` leaves readers of
  the environment without the requested identifier.
- **Consequences:** Check all three views, including on hosts with no
  `/etc/timezone`. The sandbox must present the file there too.

## D15 (2026-12-22) — Make `/etc/localtime` a symlink to the selected zone

- **Status:** accepted
- **Decided by:** user
- **Question:** “For `--tz Europe/Berlin`, which representation should we
  provide?”
- **Decision:** “A”. The sandbox's `/etc/localtime` points to
  `/usr/share/zoneinfo/Europe/Berlin` in this example.
- **Alternatives:** A regular file with the same bytes loses the identifier
  available through `readlink`. Binding over the host symlink's target
  would leave the host name visible and shadow that zone's own data.
- **Consequences:** Verify the link target as well as the time zone data.
  Keep the original zoneinfo entries intact inside the sandbox.

## D16 (2026-12-22) — Accept installed zoneinfo identifiers and aliases

- **Status:** accepted
- **Decided by:** user
- **Question:** “Which formats should `--tz` accept?”
- **Decision:** “A”. Accept only installed zoneinfo identifiers, including
  aliases such as `US/Eastern` when installed.
- **Alternatives:** Numeric UTC offsets and POSIX expressions may lack a
  matching zoneinfo entry for the symlink. Arbitrary filesystem paths
  would let the option refer outside the zoneinfo database.
- **Consequences:** Validate the identifier for either option spelling.
  Cover installed names, aliases, offsets, expressions and paths in tests.

## D17 (2026-12-22) — Reject an unknown time zone before startup

- **Status:** accepted
- **Decided by:** user
- **Question:** “What should happen if the requested timezone doesn't exist?”
- **Decision:** “A”. Report the unknown zone and stop before launching
  the app.
- **Alternatives:** Warning and falling back to the host zone or UTC
  would run the app with a different time zone than requested.
- **Consequences:** Check that an unknown identifier produces an error,
  a non-zero status and no app launch. Host inheritance applies only
  when the option is omitted.

## D18 (2026-12-22) — Preserve the exact zone name in the sandbox shape

- **Status:** accepted
- **Decided by:** user
- **Question:** “Should they share a sandbox?” The two runs requested
  `US/Eastern` and `America/New_York`, which can refer to the same data.
- **Decision:** “A.” Keep the identifier exactly as supplied in the
  sandbox shape, `TZ`, `/etc/timezone` and the `/etc/localtime` link target.
- **Alternatives:** Canonicalising aliases before matching would let a
  joining app observe a different name from the one requested.
- **Consequences:** Different identifiers yield different default zygote
  IDs and conflict under the same explicit `-z ID`. With the same
  identifier, `--timezone` and `--tz` contribute the same shape.

## D19 (2026-12-22) — Keep the options independent and omit a harness preset

- **Status:** accepted
- **Decided by:** user
- **Question:** “Should `ai-harness-cage` also introduce a dedicated preset
  for running AI harnesses?”
- **Decision:** “A”. Users select the time zone, routes, gateway mapping
  and DNS settings explicitly through individual options.
- **Alternatives:** A dedicated preset would bundle isolation settings
  before sandpad has a general mechanism for profiles.
- **Consequences:** The launcher and editor expose the individual options.
  Any future profile mechanism can address presets separately.

## D20 (2026-12-22) — Validate network settings together and match them on joins

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How should options that depend on the selected network interact?
- **Decision:** Require a named primary for gateways, networking for DNS
  and gateway mapping, and IPv6 activation for IPv6 resolver addresses.
  Match explicit policy on joins, equating omitted DNS with inherit.
- **Alternatives:** Silently ignoring options when disconnected could
  leave a launcher with settings that never take effect.
- **Consequences:** Share validation and argument formatting with the editor.
  Keep DNS addresses in the order supplied.

## D21 (2026-12-22) — Route selected resolvers on the primary link

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can DNS use several upstreams through a pinned interface?
- **Decision:** Give the resolver the selected addresses and install
  host-specific routes in the sandbox when needed to keep them on the
  primary link. Reserve host DNS forwarding for plain inherited networking.
- **Alternatives:** A single forwarder per family cannot express ordered
  failover within a family. A secondary link's subnet may win over the
  default route if DNS relies solely on that default.
- **Consequences:** A dedicated route affects other traffic to that same
  address. Test the effective route and the resolver contents together.

## D22 (2026-12-22) — Provide a private view of the time zone files

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can the link and file be supplied when /etc is read-only?
- **Decision:** Layer a private directory containing the link and a file
  mountpoint over the selected /etc, then bind the name from memory.
- **Alternatives:** Following an existing symlink to its target can shadow
  another zone. Copying /etc would expose a stale snapshot of system files.
- **Consequences:** Test bubblewrap overlay support, cleanup and box layers.

## D23 (2026-12-22) — Separate gateway DNS from loopback translation

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can DNS use a server that also names the mapped gateway?
- **Decision:** For that server only, publish a private DNS alias of the
  same family and set pasta's DNS target to the selected server. Keep
  server order and avoid alias collisions with the other servers.
- **Alternatives:** Direct port 53 traffic to the mapped address went to
  loopback in a pasta trace. Turning mapping off would change other ports.
- **Consequences:** This case needs pasta with `--dns-host`. The bridge
  probe showed the host socket bound to the selected device and targeting
  the gateway. A pinned socket may be unable to connect to loopback even
  when a non-DNS connection is translated.

## D24 (2026-12-22) — Bootstrap IPv6 on tunnels without a link-local address

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can pasta start IPv6 on a global-only tunnel?
- **Decision:** Give pasta a temporary link-local router and disable its
  router advertisements. Replace the temporary default before release
  with the requested default or the link's inherited defaults, if any.
- **Alternatives:** On the test tunnel pasta rejected the outbound IPv6
  pin without a link-local router. Dropping the pin could leak traffic.
- **Consequences:** The tunnel retains its /128. Its host routes and
  policy rules are read only.

## D25 (2026-12-22) — Check the effective files of a layered box

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How should per-run settings interact with a writable /etc?
- **Decision:** Use a private fuse-overlayfs mount with the box's writable
  upper for a time zone override. Stop if that upper masks the private link
  or file mountpoint. Cover a saved regular resolver file for the run and
  stop on a conflicting resolver symlink.
- **Alternatives:** A read-only /etc would prevent persistent package
  changes. Replacing saved entries could alter other runs. Trusting the
  host layout gave inconsistent time zone files in a scratch box.
- **Consequences:** Existing files survive. A conflicting box needs a
  different layout or a separate box to use the affected option.
