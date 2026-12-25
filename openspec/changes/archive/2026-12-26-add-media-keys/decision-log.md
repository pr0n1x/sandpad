# Decision log

## D1 (2026-12-25) — Make media controls an independent sandbox grant

- **Status:** superseded by D5
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can a sandbox player participate in desktop media key handling?
- **Decision:** Add `-a mpris` for the whole sandbox. Publish each player to the desktop and let the desktop select the active one.
- **Alternatives:** Automatic publication reveals playback in existing boxes. Binding the host bus exposes unrelated services. A global shortcut targeting one Firefox bypasses desktop selection.
- **Consequences:** The CLI, profiles, editor and sandbox matching must agree. Any app in a granted sandbox can influence desktop player selection.

## D2 (2026-12-25) — Limit the permission to playback state and play/pause

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which parts of the player should the host see?
- **Decision:** Expose Play, Pause, PlayPause, playback status and relevant capability flags. Supply a generic identity and local defaults for other required properties.
- **Alternatives:** Forwarding arbitrary MPRIS data could reveal private titles, URLs or artwork and permit actions such as opening a URI. A command-only relay omits state needed by desktop selectors.
- **Consequences:** Desktop clients can tell when playback changes and control it. They see a generic player. Test the filtered surface with KDE and the Firefox snap binary.

## D3 (2026-12-25) — Run the bridge for the lifetime of the private bus

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which process owns media registration and what happens on failure?
- **Decision:** Reuse the sandbox owner's managed bus. Require the local bridge at startup and recover host publication independently of application lifetime.
- **Alternatives:** Per-launch helpers duplicate players on joins. Requiring a working desktop throughout the run would interrupt apps when the host bus goes away. Capture attribution would add a systemd dependency for a sandbox-wide grant.
- **Consequences:** Separate managed bus setup from capture-specific registration. Bound the work per sandbox, track private ownership changes and withdraw stale players.

## D4 (2026-12-25) — Bind each host player to one private registration

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How can the desktop distinguish identical Firefox names and avoid sending a command to a replacement?
- **Decision:** Use a separate host connection with a generated MPRIS name per private player registration. Pin the private unique owner and rebuild the public state from validated properties.
- **Alternatives:** Reusing private names risks collisions across buses. Sharing a single connection makes calls to its unique name ambiguous. Forwarding messages verbatim would let private peers choose host payloads.
- **Consequences:** Limit concurrent connections and pending work. Listen for ownership and playback changes before taking snapshots. Cancel pending work on withdrawal.

## D5 (2026-12-25) — Name the independent sandbox grant `mediactl`

- **Status:** accepted
- **Decided by:** user
- **Question:** What should the media control permission be called?
- **Decision:** “I prefer mediactl”
- **Alternatives:** The user found `mpris` hard to remember and chose `mediactl` over `media-keys`, `media-controls`, `playback` and `media`.
- **Consequences:** Use `-a mediactl` in the CLI and the same grant name in profiles and the editor. Keep D1's sandbox-wide scope and desktop player selection. MPRIS remains the protocol.

## D6 (2026-12-25) — Limit simultaneous publications to 16 per sandbox

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How much host work can a sandbox create by registering players?
- **Decision:** Allow 16 simultaneous player tasks per sandbox. Queue other live names until a slot opens. Coalesce private property notifications and use the desktop bridge's five-second timeout for state reads and control calls.
- **Alternatives:** One slot prevents independent control of multiple players. Unbounded connections let private apps exhaust host bus resources. Dropping excess names permanently requires players to register again.
- **Consequences:** Each task holds at most one host connection. On a host outage it retries from 250 milliseconds up to ten seconds between attempts. The desktop sees locally generated state changes after fresh property reads.
