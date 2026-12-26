# Spec Delta

## MODIFIED Requirements

### Requirement: Launcher attribution

Descendants SHALL inherit their launcher's identity. An explicit `--app-id` SHALL register the effective ID before the first portal request on a host connection. On failure Sandpad SHALL reject the request and report the error. Without this option it SHALL omit registration. Neither identity SHALL affect sandbox matching.

#### Scenario: A second launcher
- **WHEN** a joined launch hands work to a running instance
- **THEN** the instance's requests retain its original identity and a separate app uses its own launch identity

#### Scenario: Unusable registration
- **WHEN** the host cannot register an explicit ID
- **THEN** the application keeps running and the failed request is never retried anonymously
