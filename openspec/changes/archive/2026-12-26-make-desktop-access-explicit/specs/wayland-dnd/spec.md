# Spec Delta

## MODIFIED Requirements

### Requirement: Opt-in file translation

Sandpad SHALL enable native Wayland file drag translation through `-a dndwhost` in the CLI, profiles and launcher editor. The grant SHALL affect sandbox matching. Translation SHALL imply Wayland via the relay. The direct socket SHALL be mounted only with Wayland access and no translation. Translation SHALL leave clipboard and unrelated non-file transfers unchanged.

#### Scenario: Explicit grant
- **WHEN** a caller requests translation for a running named sandbox without it
- **THEN** the join fails with an option mismatch

#### Scenario: Clipboard
- **WHEN** a user copies the text of a file URI through the clipboard with the grant enabled
- **THEN** the text remains unchanged
