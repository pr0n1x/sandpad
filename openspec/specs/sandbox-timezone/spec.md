# sandbox-timezone Specification

## Purpose

Let each run choose the time zone applications see and keep that choice consistent for joined commands.

## Requirements

### Requirement: Select an installed time zone for this run
Sandpad SHALL accept `--timezone ZONE` and `--tz ZONE` as equivalent options for an installed zoneinfo identifier or alias. It SHALL inherit the host time zone when omitted and leave no persistent override in the box or on the host.

#### Scenario: An override ends with the run
- **WHEN** a box runs with `--tz Europe/Berlin` and later starts a new sandbox with no override
- **THEN** the new sandbox inherits the host time zone

#### Scenario: Invalid selection
- **WHEN** the zone is unknown, a filesystem path, a numeric offset or an arbitrary POSIX expression
- **THEN** sandpad names the invalid selection and exits unsuccessfully before the app starts

### Requirement: Present the exact requested name
The sandbox SHALL expose the supplied identifier in TZ and /etc/timezone and a symlink /etc/localtime pointing to /usr/share/zoneinfo/ZONE. Other installed zones SHALL keep their original data.

#### Scenario: Alias on a host without a timezone file
- **WHEN** a run requests the installed alias US/Eastern and the host lacks /etc/timezone
- **THEN** TZ and the file both say US/Eastern and the link target is /usr/share/zoneinfo/US/Eastern

### Requirement: Match the time zone when joining
The exact zone name SHALL participate in sandbox identity. Saving and reopening a launcher SHALL preserve that name.

#### Scenario: Equivalent flags
- **WHEN** otherwise matching runs use the same identifier with different option spellings
- **THEN** they can share the sandbox and joined commands see that zone

#### Scenario: Distinct aliases
- **WHEN** matching runs request US/Eastern and America/New_York
- **THEN** they get separate default sandboxes and reusing a single explicit zygote name reports a shape mismatch
