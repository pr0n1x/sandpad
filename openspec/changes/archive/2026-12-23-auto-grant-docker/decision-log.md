# Decision log

## D1 (2026-12-23) — Direct Docker launches imply the Docker grant

- **Status:** accepted
- **Decided by:** user
- **Question:** When should the launcher add Docker access automatically?
- **Decision:** "if a running binary is docker -a docker should be added automatically as --snap for app under /snap folder"
- **Alternatives:** Repeating the grant manually is redundant for direct Docker calls.
- **Consequences:** Implicit and explicit launches use the same proxy and matching rules.

## D2 (2026-12-23) — Recognize the system client

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** What identifies the Docker executable?
- **Decision:** Match the resolved system client in `/usr/bin` or `/usr/local/bin`, including the merged `/bin` path. Keep custom installations explicit.
- **Alternatives:** Matching a basename alone gives a namesake in a project directory the host daemon grant.
- **Consequences:** The launcher recognizes the client after PATH lookup. The rule assumes trusted system paths and box contents.
