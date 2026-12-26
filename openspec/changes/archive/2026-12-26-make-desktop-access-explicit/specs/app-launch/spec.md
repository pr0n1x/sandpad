# Spec Delta

## MODIFIED Requirements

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
