# Decision log

## D1 (2026-12-26) — Set command environment variables

- **Status:** accepted
- **Decided by:** user
- **Question:** Which flags set variables?
- **Decision:** "add -e | --env cli argument to set environment varialbes and create a profile and box for using claude"
- **Alternatives:** A shell wrapper alone would omit the requested flags.
- **Consequences:** Command settings must work in the launcher and saved profiles.

## D2 (2026-12-26) — Merge literal assignments by name

- **Status:** accepted
- **Decided by:** agent (assumption; confirm at review)
- **Question:** How should repeated settings, profiles and joins interact?
- **Decision:** Use portable names and literal strings including empty values. The last CLI assignment takes precedence over that name in a TOML map. Apply edits at app execution only. Reject incompatible TZ and time zone settings.
- **Alternatives:** Replacing all variables loses unrelated profile settings. Setting variables on setup processes could change their PATH or runtime directory. A sandbox key containing values would expose them in the registry.
- **Consequences:** Fresh launches use env after setup. Joins use command environment edits. Values are visible in arguments and any saved settings.
