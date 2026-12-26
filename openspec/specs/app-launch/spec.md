# app-launch Specification

## Purpose

Let a project script locate the project through the name used to launch it.

## Requirements

### Requirement: Shared executable symlinks

Sandpad SHALL preserve the invocation path of a relative executable symlink
when the link and its target are both available through explicit directory
binds.

#### Scenario: Direct project wrapper

- **WHEN** a caller launches `./stack/compose` under `-W` and that link points to `context/compose` within the project
- **THEN** the script sees `stack/compose` in its invocation path and can follow the link to `stack/context/compose`

#### Scenario: Link outside the shared tree

- **WHEN** a relative executable link is hidden by the private home and its target is shared
- **THEN** the target remains executable without exposing the link's directory

### Requirement: Desktop entry identity

Sandpad SHALL accept `--app-id ID|FILE` before the command. Sandpad SHALL use a plain valid application ID verbatim or derive it from a local desktop filename, path or file URI by removing one final `.desktop` suffix. Both forms SHALL use the same validation rules. This metadata SHALL grant no access, change no sandbox matching and leave application arguments intact.

#### Scenario: Local file URI

- **WHEN** a caller supplies `--app-id file:///home/me/My%20Apps/org.mozilla.firefox.sandpad.runet.desktop`
- **THEN** the launcher's application ID is `org.mozilla.firefox.sandpad.runet`, as for the equivalent local path

#### Scenario: An existing application handles the next invocation

- **WHEN** a second invocation differs only in the presence or value of `--app-id`
- **THEN** it can join the same default or named zygote and reach the existing instance on its private session bus

#### Scenario: Profile override

- **WHEN** a selected profile supplies `app-id` and the command line supplies a different desktop entry
- **THEN** the explicit value is used and a confirmed profile save retains that value

#### Scenario: Unusable desktop location

- **WHEN** the effective value is empty, an unexpanded field code, a remote URI or an invalid desktop filename
- **THEN** Sandpad reports an error for `--app-id` before saving or launching

#### Scenario: Editor test launch

- **WHEN** the editor loads and saves `sandpad --app-id %k -p runet firefox %U`
- **THEN** the entry retains both field codes
- **AND** a test launch passes the target desktop path as one argument and omits the empty URL list

#### Scenario: Direct ID
- **WHEN** a caller supplies `--app-id org.mozilla.firefox`
- **THEN** the launch has ID `org.mozilla.firefox` without any file lookup or desktop grant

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
