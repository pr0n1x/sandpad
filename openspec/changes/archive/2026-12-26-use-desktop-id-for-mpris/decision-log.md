# Decision log

## D1 (2026-12-26) — Use the launcher's desktop ID for MPRIS

- **Status:** accepted
- **Decided by:** user
- **Question:** Where should the bridge get a desktop entry for a sandboxed player?
- **Decision:** “sandpad has --desktop argument and you can use it for mpris.”
- **Alternatives:** The generic label alone hides which launcher owns a player. Forwarding the app's own claim would let an untrusted process choose an unrelated host entry.
- **Consequences:** Use the existing host-side ID derivation and keep track metadata private.

## D2 (2026-12-26) — Put the ID in both root properties

- **Status:** superseded by D4
- **Decided by:** agent (assumption, confirm at review)
- **Question:** For `--desktop firefox-runet.desktop`, which MPRIS fields should use the launcher ID?
- **Decision:** Use the ID for both `DesktopEntry` and `Identity`. Keep the Sandpad bus name and the generic fallback.
- **Alternatives:** Setting only DesktopEntry leaves clients displaying Identity with identical labels. Reading Name from the file would introduce file access and locale handling. Desktop IDs may contain characters such as + that cannot appear in bus names.
- **Consequences:** The visible label is the filename stem. The Bluetooth proxy continues to address each player separately.

## D3 (2026-12-26) — Attribute players per launch

- **Status:** superseded by D4
- **Decided by:** agent (assumption, confirm at review)
- **Question:** Which ID applies when different launchers join one sandbox?
- **Decision:** Reuse the host's scope table and private bus credentials for the player owner. Media-only commands need a scope only with an explicit desktop ID. Use the generic label when the owner cannot be attributed.
- **Alternatives:** A sandbox-wide ID would mislabel joined commands. Splitting sandboxes by desktop ID would break existing application handoff. Requiring scopes for all media players would add dependencies to ordinary launches.
- **Consequences:** Explicitly identified media launches need scope support. The owner must accept later registrations even when it started with no ID. Capture grant checks remain independent.

## D4 (2026-12-26) — Identify players without a desktop ID by sandbox

- **Status:** accepted
- **Decided by:** user
- **Question:** What should identify a player when the launcher supplies no desktop ID?
- **Decision:** “What if --destkop is not set, could you add a sandbox identification based on sandbox nam?” This supersedes the generic fallback in D2 and D3. Keep the verified desktop ID for both properties and the per-launch ownership checks.
- **Alternatives:** Using Sandpad alone leaves named sandboxes indistinguishable.
- **Consequences:** A player without a verified launch ID uses the sandbox display label. Launch scopes remain optional for media without a desktop ID.

## D5 (2026-12-26) — Prefer the zygote name, then the explicit box name

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** Which name and properties identify an unnamed player?
- **Decision:** Use `Sandpad (name)` for Identity, taking the final component of the owner's effective `-z` or `-b` argument in that order. Skip blank names and control characters. Keep `Sandpad` if neither is usable and omit DesktopEntry.
- **Alternatives:** A box alone cannot distinguish named sandboxes sharing it. A full path discloses parent directories. Synthesizing a desktop entry could associate the player with an unrelated installed application.
- **Consequences:** All players in a sandbox share the same fallback across reconnects. A verified launcher ID still takes precedence.

## D6 (2026-12-26) — Describe the launcher ID across grants

- **Status:** accepted
- **Decided by:** user
- **Question:** How should the help describe `--desktop`?
- **Decision:** Preserve “This grants no access to the file or the host session bus.” Explain the uses across grants. The user suggested “useful for screencast,screenshot,dndwhost and mediactl”.
- **Alternatives:** Highlighting only media hides the portal uses. The Wayland file drop relay works independently of launcher identity.
- **Consequences:** List screencast, screenshot, colorpick and mediactl in the option help and README. Keep the MPRIS property details under mediactl.
