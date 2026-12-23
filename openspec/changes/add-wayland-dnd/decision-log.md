# Decision log

## D1 (2026-12-23) — Keep Wayland file transfer separate

- **Status:** accepted
- **Decided by:** user
- **Question:** Should we split implementation into two OpenSpec changes?
- **Decision:** “A” selected separate portal and drag-and-drop changes.
- **Alternatives:** A combined change would couple unrelated transports.
- **Consequences:** The Wayland path works independently of any session bus bridge.

## D2 (2026-12-23) — Make translation opt-in

- **Status:** accepted
- **Decided by:** user
- **Question:** Which grant and display systems should participate?
- **Decision:** “A and rename it to dndwhost” and “Wayland only”.
- **Alternatives:** The shorter dnd name hides the host boundary. X11 and XWayland would require other mechanisms.
- **Consequences:** Use -a dndwhost. Preserve ordinary behavior when absent.

## D3 (2026-12-23) — Map only reachable files

- **Status:** accepted
- **Decided by:** user
- **Question:** Which files should the receiving client see?
- **Decision:** “file drug and drop should work of file is reachable by the box”. Include files and directories, handle symlinks, support both directions and cross-box translation when both participate.
- **Alternatives:** Automatic import or mounting extends access. Partial groups lose the original selection.
- **Consequences:** Check every item using existing mappings before forwarding any.

## D4 (2026-12-23) — Keep move semantics

- **Status:** accepted
- **Decided by:** user
- **Question:** What if a move is disallowed?
- **Decision:** “B. but only if both sides (paths) has write access, I suppose” and “reject for both cases instead of a fallback to copy”.
- **Alternatives:** Falling back to a copy changes the requested operation.
- **Consequences:** A single failed write check rejects a one-file or multi-file move.

## D5 (2026-12-23) — Check the two mapped views

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** What can the bridge check before the receiving client acts?
- **Decision:** Check every dragged item and parent in both mapped views. Leave the final destination directory check to the receiver.
- **Alternatives:** Wayland transfers an offer through a descriptor. The receiving application chooses a destination outside the protocol. Requiring that address would normally block all moves.
- **Consequences:** Validate this interpretation at review. Never report a failed transfer as a successful move.

## D6 (2026-12-23) — Mediate file offers at the Wayland socket

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How can the mediation preserve normal desktop behavior?
- **Decision:** Use a sandbox-owned relay for local file URI lists, with effective grant matching and bounded buffering.
- **Alternatives:** Changing application binaries misses other clients. Rewriting all selection data would alter clipboard behavior.
- **Consequences:** Prove descriptor and extension handling, cancellation and move negotiation before general use.

## D7 (2026-12-24) — Bound the relay and check the active mounts

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How should the relay handle aliases, extension descriptors and early reads?
- **Decision:** Include the display and bind order in matching. Resolve candidates against the live init and host roots. Use a table of FD signatures, per-client object state and separate bounded transfer pipes. Require a copy-only source or an established dropped copy for a read-only item.
- **Alternatives:** Lexical rewriting misses shadowed shares. Guessing descriptor positions from socket reads can mix unrelated pipes. Delivering read-only paths while a move remains possible can expose an invalid move.
- **Consequences:** Unknown FD-bearing extensions need table entries. An eager client may lose a read-only offer. Cap transfers at 32 with 10 seconds, 1 MiB per list and 1,024 lines per transfer. A late failure can revoke completion but cannot retract data already delivered.
