# Decision log

## D1 (2026-12-26) — Require explicit desktop access

- **Status:** accepted
- **Decided by:** user
- **Question:** Which option should enable desktop mounts?
- **Decision:** “I prefer -a desktop”. Start with desktop resources absent.
- **Alternatives:** A GUI switch misrepresents apps that can run with fewer resources. A harness switch leaves ordinary commands overprivileged.
- **Consequences:** Existing desktop entries and their actions need a grant.

## D2 (2026-12-26) — Accept direct application IDs

- **Status:** accepted
- **Decided by:** user
- **Question:** How should desktop identity coexist with the grant?
- **Decision:** “rename --desktop to --app-id and extend it's behaviour. if it sees a desktop file it can use it, if it's just an app-id -- ok use as is”
- **Alternatives:** Keeping both names confuses identity with the desktop grant.
- **Consequences:** CLI, profiles and editor use app-id. Local desktop locations retain filename validation and %k expansion.

## D3 (2026-12-26) — Share the permission implications

- **Status:** accepted
- **Decided by:** user
- **Question:** How should grants that depend on others work?
- **Decision:** “code might contain a dependencies mapping between permissions.” Use the agreed desktop bundle, Wayland dependency and capture families.
- **Alternatives:** Separate checkbox and CLI rules can disagree. Making every desktop feature depend on the bundle grants unrelated resources.
- **Consequences:** Save explicit selections and compare resolved access. Keep USB device exposure separate.

## D4 (2026-12-26) — Record desktop access even when empty

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How can a restricted launch avoid joining an already running sandbox with implicit mounts?
- **Decision:** Include a desktop access record for every sandbox and identify the selected Wayland endpoint when granted. Clear inherited display and audio connection hints when disabled.
- **Alternatives:** Recording positive grants alone would make a restricted launch match a running sandbox with broader mounts.
- **Consequences:** Incompatible named sandboxes require a restart. Explicit command environment assignments still win.
