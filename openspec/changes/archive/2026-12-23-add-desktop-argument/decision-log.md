# Decision log

## D1 (2026-12-23) — Use the launcher's own desktop entry

- **Status:** accepted
- **Decided by:** user
- **Question:** Does Desktop entry have a placeholder with self path?
- **Decision:** “add --desktop argument” for the proposed `Exec=sandpad --desktop %k -p runet firefox %U`.
- **Alternatives:** Generating a second desktop entry would duplicate the launcher's existing metadata.
- **Consequences:** Derive the application ID from the filename. The editor must keep the field code until launch.

## D2 (2026-12-23) — Treat the ID as host launch metadata

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** What should the option do before a host portal bridge exists?
- **Decision:** Derive and validate the application ID on the host. Keep sandbox matching and access unchanged. Accept the editor's filename conventions and local file URIs without requiring a saved entry.
- **Alternatives:** Reading the file would exclude unsaved drafts. Registering a separate bus connection would have no effect on a future bridge's connection. Using the ID as proof of identity would trust a caller-supplied string.
- **Consequences:** Expose the derived ID through the launcher library. Actual registration belongs on the connection that makes portal calls.

## D3 (2026-12-23) — Preserve explicit settings

- **Status:** accepted
- **Decided by:** agent (assumption, confirm at review)
- **Question:** How should profiles and the editor support the option?
- **Decision:** Use an optional scalar profile setting and an opt-in editor field. Expand standalone `%k` in the editor's test command using the target path.
- **Alternatives:** Automatically changing every entry would override profiles. Dropping the placeholder would leave the next argument in the value position.
- **Consequences:** File and URL placeholders remain independent. A literal unexpanded `%k` at runtime is an error.

## D4 (2026-12-23) — Keep desktop identity independent of zygote matching

- **Status:** accepted
- **Decided by:** user
- **Question:** “I mean should --desktop argument be a part of the zygote or not”
- **Decision:** “Agree. Keep going” confirmed that both the path and derived ID stay out of zygote matching, including when portal access is enabled.
- **Alternatives:** A single identity per zygote would either mislabel other clients or require splitting the sandbox, disrupting hand-off to a running instance sharing the same box home.
- **Consequences:** A new invocation can contact an existing instance on the shared private bus. Its launcher cannot change that instance's identity. Portal integration must associate requests with their originating client.
