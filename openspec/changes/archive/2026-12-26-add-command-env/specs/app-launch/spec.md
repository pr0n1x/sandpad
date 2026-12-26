## ADDED Requirements

### Requirement: Set command environment variables

Sandpad SHALL accept repeated `-e NAME=VALUE` and `--env NAME=VALUE` before the app. Names SHALL match `[A-Za-z_][A-Za-z0-9_]*`. Values SHALL be literal strings after the first equals sign, with the last assignment winning. These settings SHALL apply only to the command, leaving sandbox matching and setup unchanged. Desktop launcher edits SHALL preserve them.

#### Scenario: Literal values
- **WHEN** a caller supplies `-e A=old --env 'A=x=y z' -e B=` before the command
- **THEN** the app receives A equal to `x=y z` and B set to the empty string

#### Scenario: Invalid request
- **WHEN** an assignment lacks an equals sign, has an invalid name or contains a NUL, or the effective TZ contradicts an explicit time zone
- **THEN** the request fails before saving or running the app

#### Scenario: Different commands share a sandbox
- **WHEN** initial, joined or detached commands set different values for a variable
- **THEN** each sees its own value even in the same named sandbox
