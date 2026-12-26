# sandbox-machine-id Specification

## Purpose
Choose a machine ID for applications independently of the host installation.

## Requirements

### Requirement: Select a private machine ID
Sandpad SHALL accept `--machine-id ID` with 32 hexadecimal digits other than all zeros, or `random`. Omission SHALL preserve the existing view. The selected ID SHALL appear as one lowercase line in read-only /etc/machine-id and at /var/lib/dbus/machine-id when present. The override SHALL leave existing host and box file contents intact.

#### Scenario: Explicit ID
- **WHEN** a caller supplies a valid uppercase ID
- **THEN** the app sees the lowercase value followed by one newline, including with a time zone override or a system layer

#### Scenario: Invalid ID
- **WHEN** an ID is malformed or all zero
- **THEN** saving or launching fails before creating a box or changing the profile

### Requirement: Preserve machine ID selection
Profiles and desktop launchers SHALL retain the selection. CLI overrides SHALL win. Matching SHALL include the normalized setting. Random selection SHALL produce a fresh ID for each new sandbox and reuse it for commands joining that sandbox.

#### Scenario: Profile and joins
- **WHEN** a profile requests random and a command with the same setting joins its sandbox
- **THEN** both commands observe the same ID and a separate sandbox receives a different ID

#### Scenario: Named sandbox mismatch
- **WHEN** a caller requests a different ID setting for a running named sandbox
- **THEN** the command is refused with the machine ID option in the mismatch

### Requirement: Generate an ID for a box profile

The generator SHALL print one fresh machine ID suitable for saving with a named box. A saved literal SHALL remain stable across separate sandboxes.

#### Scenario: Generate once
- **WHEN** a caller saves a generated ID and a box name in a profile and launches the profile twice with separate sandboxes
- **THEN** both runs see the generated ID
