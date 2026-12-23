## ADDED Requirements

### Requirement: Desktop entry identity

Sandpad SHALL accept `--desktop FILE` before the command and derive the application ID from the local filename with one final `.desktop` suffix removed. This metadata SHALL grant no access, change no sandbox matching and leave application arguments intact.

#### Scenario: Local file URI

- **WHEN** a caller supplies `--desktop file:///home/me/My%20Apps/org.mozilla.firefox.sandpad.runet.desktop`
- **THEN** the launcher's application ID is `org.mozilla.firefox.sandpad.runet`, as for the equivalent local path

#### Scenario: An existing application handles the next invocation

- **WHEN** a second invocation differs only in the presence or value of `--desktop`
- **THEN** it can join the same default or named zygote and reach the existing instance on its private session bus

#### Scenario: Profile override

- **WHEN** a selected profile supplies `desktop` and the command line supplies a different desktop entry
- **THEN** the explicit value is used and a confirmed profile save retains that value

#### Scenario: Unusable desktop location

- **WHEN** the effective value is empty, an unexpanded field code, a remote URI or an invalid desktop filename
- **THEN** Sandpad reports an error for `--desktop` before saving or launching

#### Scenario: Editor test launch

- **WHEN** the editor loads and saves `sandpad --desktop %k -p runet firefox %U`
- **THEN** the entry retains both field codes
- **AND** a test launch passes the target desktop path as one argument and omits the empty URL list
