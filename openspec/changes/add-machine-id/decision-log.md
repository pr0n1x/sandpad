# Decision log

## D1 (2026-12-26) — Add a machine ID option

- **Status:** accepted
- **Decided by:** user
- **Question:** How should the launcher expose machine ID selection?
- **Decision:** "add --machine-id cli argument"
- **Alternatives:** A profile-only setting would omit the requested CLI.
- **Consequences:** The option must work independently of a profile.

## D2 (2026-12-26) — Scope the ID to a sandbox

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** Which values, lifetime and paths should be supported?
- **Decision:** Accept a nonzero 32-digit hexadecimal ID or random. Normalize hex to lowercase. Generate random IDs once per new sandbox. Present read-only files at the system and D-Bus locations and retain the existing view when omitted.
- **Alternatives:** Per-command generation would disagree across joins. Writing generated IDs into a box would couple concurrent sandboxes. A single file would leave a separate D-Bus copy visible.
- **Consequences:** Match on the setting. Use memory-backed mounts and check layered paths before mounting.

## D3 (2026-12-26) — Generate a fixed ID to save with a box profile

- **Status:** accepted
- **Decided by:** user
- **Question:** How should a user keep one machine ID for repeated runs?
- **Decision:** "create a script or a program to generate machine id. I'm intrested in setting one for each box not for each run. --machine-id random is still useful, but I'm going to use a fixed one"
- **Alternatives:** Fresh random IDs alone would change across sessions.
- **Consequences:** Provide a standalone generator. Save its output once as a literal in each selected box profile.
