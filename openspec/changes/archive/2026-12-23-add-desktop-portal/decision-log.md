# Decision log

## D1 (2026-12-23) — Separate the two transports

- **Status:** accepted
- **Decided by:** user
- **Question:** Should we split implementation into two OpenSpec changes?
- **Decision:** “A” selected separate portal and Wayland changes.
- **Alternatives:** A combined change coupled two independent protocols.
- **Consequences:** This change covers screencasting, screenshots and color picking.

## D2 (2026-12-23) — Keep a private bus

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How should applications reach host services?
- **Decision:** Offer a narrow bridge on the existing private bus.
- **Alternatives:** Replacing the bus with a filtered host connection would interfere with private application hand-off.
- **Consequences:** Only the necessary interfaces and supporting objects cross the boundary.

## D3 (2026-12-23) — Register only an explicit identity

- **Status:** accepted
- **Decided by:** user
- **Question:** What happens when --desktop is omitted?
- **Decision:** “A” leaves the host connection unregistered. Otherwise use the desktop filename stem.
- **Alternatives:** Guessing a desktop entry can label requests incorrectly. Requiring one blocks direct shell use.
- **Consequences:** Keep the ID independent of sandbox matching per add-desktop-argument D4.

## D4 (2026-12-23) — Fail a request if explicit registration fails

- **Status:** accepted
- **Decided by:** user
- **Question:** What if explicit portal registration fails?
- **Decision:** “A” rejects the affected request and reports the error.
- **Alternatives:** A silent fallback changes identity. Refusing launch blocks unrelated work.
- **Consequences:** Registration precedes portal calls on each new host connection.

## D5 (2026-12-23) — Carry identity through descendants

- **Status:** accepted
- **Decided by:** user
- **Question:** Should child processes inherit the launcher’s portal identity?
- **Decision:** “A” includes the entire launched process tree.
- **Alternatives:** Process-only attribution excludes browser helpers.
- **Consequences:** A joined launcher cannot relabel a running instance.

## D6 (2026-12-23) — Reuse mapped screenshots and copy inaccessible ones

- **Status:** accepted
- **Decided by:** user
- **Question:** How should the box receive screenshots?
- **Decision:** “C with fallback to A” followed by “we shouldn’t move, only copy”. Resolve collisions in the box.
- **Alternatives:** Moving a host file interferes with the producer’s filename counter. Always copying duplicates accessible files.
- **Consequences:** Translate existing mappings first. Leave host originals and destination files intact.

## D7 (2026-12-23) — Mirror home and temporary paths

- **Status:** accepted
- **Decided by:** user
- **Question:** Where should copies go?
- **Decision:** “It should be as on host but in the box”. “A” preserves paths under private /tmp as well.
- **Alternatives:** A single fixed directory loses the producer’s organization.
- **Consequences:** Create missing directories and preserve original filenames where free.

## D8 (2026-12-23) — Localize other screenshot destinations

- **Status:** accepted
- **Decided by:** user
- **Question:** What about inaccessible locations outside the home and /tmp?
- **Decision:** “$XDG_PICTURES_DIR/Screenshots”. “agree” to box settings, host settings translated to box home, then ~/Pictures.
- **Alternatives:** Environment alone misses the localized user-dirs.dirs setting.
- **Consequences:** Append Screenshots to the first suitable directory.

## D9 (2026-12-23) — Keep screen sharing independent

- **Status:** accepted
- **Decided by:** user
- **Question:** Should screencasting imply screenshotting?
- **Decision:** “A” keeps them independent.
- **Alternatives:** Combining them exposes an additional API and file operations.
- **Consequences:** Each grant has its own policy level.

## D10 (2026-12-23) — Allow standalone color picking

- **Status:** accepted
- **Decided by:** user
- **Question:** Which grant enables PickColor?
- **Decision:** “colorpick should be separate, but screenshot activates it implicitly”.
- **Alternatives:** Requiring full screenshot access for a single color is excessive.
- **Consequences:** Compare effective grants when joining.

## D11 (2026-12-23) — Require an explicit non-interactive modifier

- **Status:** accepted
- **Decided by:** user
- **Question:** What happens when a client requests a non-interactive screenshot with screenshot only?
- **Decision:** “B” rejects with NotAllowed. Only screenshot:noninteractive allows false or omitted interactive.
- **Alternatives:** Forcing true silently changes the requested operation.
- **Consequences:** Forward allowed requests under normal host policy.

## D12 (2026-12-23) — Limit restoration by default

- **Status:** accepted
- **Decided by:** user
- **Question:** Should screencasting have a modifier for persistent permissions?
- **Decision:** “C” limits screencast to transient restoration and permits long-term restoration with screencast:persistent.
- **Alternatives:** Unconditional persistence extends approval beyond the default lifetime.
- **Consequences:** Full persistence is an explicit grant.

## D13 (2026-12-23) — Cap the requested mode

- **Status:** accepted
- **Decided by:** user
- **Question:** What happens to persist_mode=2 with only screencast?
- **Decision:** “A” downgrades to 1.
- **Alternatives:** Rejection would block clients that routinely ask for persistence.
- **Consequences:** Leave mode 0 and omitted persistence alone.

## D14 (2026-12-23) — Strip foreign restore tokens in transient mode

- **Status:** accepted
- **Decided by:** user
- **Question:** What if a previous run supplies a restore token?
- **Decision:** “A — definetely” removes unrecognized tokens and allows a fresh selection.
- **Alternatives:** A hard error prevents a user from selecting a new source.
- **Consequences:** Mode capping alone cannot prevent restoration from an existing persistent token.

## D15 (2026-12-23) — Scope transient tokens to the zygote

- **Status:** accepted
- **Decided by:** user
- **Question:** What defines the lifetime of a transient screencast permission?
- **Decision:** “C” permits reuse by the same application identity until zygote termination.
- **Alternatives:** Client or process lifetime would break restarts.
- **Consequences:** Keep a host connection per identity while transient state remains valid.

## D16 (2026-12-23) — Preserve executable symlinks

- **Status:** accepted
- **Decided by:** user
- **Question:** How should transient tokens be scoped without --desktop?
- **Decision:** “A but not resolved, because /snap/firefox/current is a symlink”. Use the absolute invocation path after PATH lookup.
- **Alternatives:** Real paths change on Snap upgrades. A single shared key mixes identities.
- **Consequences:** Use a separate internal path key and leave the portal connection unregistered.

## D17 (2026-12-23) — End live captures on disconnect

- **Status:** accepted
- **Decided by:** user
- **Question:** What happens when the requesting client disconnects?
- **Decision:** “A” closes its sessions immediately.
- **Alternatives:** Waiting for all descendants permits orphaned captures.
- **Consequences:** Track active sessions separately from reusable tokens.

## D18 (2026-12-23) — Connect to the host lazily

- **Status:** accepted
- **Decided by:** user
- **Question:** What if the host portal is unavailable?
- **Decision:** “A” starts the app, fails unavailable requests and retries on later requests.
- **Alternatives:** Requiring a running host portal blocks unrelated use.
- **Consequences:** Handle host connection loss at request time.

## D19 (2026-12-23) — Require the requested bridge

- **Status:** accepted
- **Decided by:** user
- **Question:** What if Sandpad’s bridge fails to initialize?
- **Decision:** “A” fails sandbox startup.
- **Alternatives:** Starting with a silently missing capability violates the requested configuration.
- **Consequences:** Local readiness is required before launching the app.

## D20 (2026-12-23) — Constrain file handling and request ownership

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How should host-side operations be confined?
- **Decision:** Use trusted host attribution, owner-only responses and confined, no-replace destination writes. Treat interactive as a request flag.
- **Alternatives:** Blind relay, ambient file access and trusting a claimed sender can cross security boundaries.
- **Consequences:** Prove ownership, denial and file safety with negative tests. The desktop controls actual interaction.

## D21 (2026-12-23) — Attribute launches by user scope and bus process descriptor

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How can a private client retain its launch identity after its parent exits without confusing a reused PID with the original client?
- **Decision:** Prepare a unique systemd user scope per invocation, associate its unit with the application in the host's per-zygote table, and resolve the private bus's ProcessFD in host procfs. Check the descriptor before and after the cgroup lookup.
- **Alternatives:** Parent walks lose orphaned helpers. Environment values can be changed by the app. A numeric PID can name another process by the time the host reads procfs.
- **Consequences:** This approach needs a systemd user manager, unified cgroups, procfs and a private bus supporting ProcessFD for portal launches. The bridge must get credentials from the authenticated bus, keep scope registration host-only and prevent clients from moving themselves between scopes. The integration harness exercises the scope prefix around the launcher. Ordinary CLI launches do not use it.

## D22 (2026-12-23) — Reserve the private endpoint before application startup

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** Where can the bridge start a trusted bus and associate joining launchers before releasing an app?
- **Decision:** Start an owner-managed dbus-daemon while bwrap is blocked. Verify its credentials and reserve the service name before releasing the app. Use a host-network abstract socket with peer credentials and a peer process descriptor for joins. Match the private daemon's user namespace to the app for --root. Keep the host portal connection lazy and pin its unique owner.
- **Alternatives:** An app-writable bus configuration or a race to acquire the name after startup permits impersonation. Running the bus under the host UID for --root fails EXTERNAL authentication for libdbus clients.
- **Consequences:** Portal joins require SO_PEERPIDFD. The mounted directory exposes the socket alone. The bridge worker starts after the last helper fork. Host portal loss affects requests and local bus loss ends the sandbox.

## D23 (2026-12-23) — Publish private screenshots from unnamed inodes

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How can the owner verify an effective mount and publish a complete file while the sandbox changes the target directory?
- **Decision:** Pin the init process directory before release, inspect its mounted root through openat2, and compare readable device and inode pairs. Resolve private destinations through directory descriptors, excluding symlinks and mount crossings. Copy into O_TMPFILE and use linkat to publish an unused name.
- **Alternatives:** Path prefixes miss shadowing. A named temporary file in a directory controlled by an app can be moved or replaced during a copy.
- **Consequences:** Private copies require a filesystem supporting O_TMPFILE and hard links. Refuse an unsafe destination or unsupported filesystem. The original host file and existing destination names stay intact.

## D24 (2026-12-23) — Separate live screencast sessions from restoration state

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How can a restarted app restore a selection while losing access to its old stream?
- **Decision:** Give each private session a worker bound to its creating connection. Keep transient tokens with the registered host peer and invalidate that scope on loss of service ownership, even between requests. Accept a single connected Unix stream socket for OpenPipeWireRemote.
- **Alternatives:** A connection per session loses transient approvals when a client restarts. A shared session per identity lets another client use an active stream.
- **Consequences:** Dialogs can run independently. A disconnect ends that client's sessions. The host portal remains responsible for restricting the PipeWire remote to approved sources.
