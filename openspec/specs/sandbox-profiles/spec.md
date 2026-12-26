# sandbox-profiles Specification

## Purpose

Reuse named sandbox settings across commands while keeping grants and overrides explicit.

## Requirements

### Requirement: Select one profile
Sandpad SHALL load the named top-level table in `~/sandpad/profile.toml` only when requested with `-p NAME` or `--profile NAME`. A missing or invalid selection SHALL stop startup. The profile SHALL contain only Sandpad options.

#### Scenario: Edit settings directly
- **WHEN** the user writes a `[vpnina101]` table with `network = "vpnina101"`, `ip-route = "10.9.0.1"` and `dns = "1.1.1.1"`
- **THEN** selecting that profile supplies those three settings and saving it previews the same named fields

#### Scenario: Explicit selection
- **WHEN** a selected profile supplies a box and time zone
- **THEN** the app runs with both settings and receives its own arguments unchanged

#### Scenario: Bad input
- **WHEN** the selected profile contains an unknown key, the wrong value type, a command, another profile, a save or a reset
- **THEN** the run fails before launching or modifying a box

### Requirement: Apply overrides
CLI options SHALL take precedence regardless of selector position. Each supplied list SHALL replace its profile counterpart, grouping all binds together and all access grants together. Validate the combined settings and use them for sandbox identity. Desktop launchers SHALL retain profile references and explicit overrides.

#### Scenario: Network inherited
- **WHEN** the profile supplies a named interface and the CLI supplies a DNS override
- **THEN** the run uses both and matches the equivalent direct invocation

#### Scenario: Narrower access
- **WHEN** the profile grants USB and root and the CLI supplies only `--allow camera`
- **THEN** the only grant is camera

### Requirement: Grant access
Sandpad SHALL accept repeated and comma-separated grants through `-a` or `--allow`. Camera, USB, X11 and root-on-request retain their existing behaviour.

The profile field `allow` SHALL accept a permission name, a comma-separated string or an array of individual permission names. The save preview and saved table SHALL use an array whenever they include `allow`.

#### Scenario: Save one permission
- **WHEN** a user reads a profile containing `allow = "camera"` and saves a copy
- **THEN** the preview and copy contain `allow = ["camera"]`

#### Scenario: Read multiple permissions
- **WHEN** a user selects a profile with `allow = ["camera", "usb"]`
- **THEN** it grants the same access as `allow = "camera,usb"`

#### Scenario: Multiple grants
- **WHEN** a run requests `-a=usb,camera`
- **THEN** it receives the same grants as `--allow usb --allow camera`

#### Scenario: Name overlaps a grant
- **WHEN** the user supplies `-p root`
- **THEN** Sandpad looks up the profile named root and grants nothing based on the name

### Requirement: Confirm profile writes
`--save-profile NAME` SHALL show the effective options and warn before creation or replacement. Only explicit confirmation SHALL write the selected entry. Saving SHALL work without an app, preserve unrelated profiles, exclude app arguments and finish without starting a sandbox.

#### Scenario: Refusal or EOF
- **WHEN** the user declines, gives an empty answer or closes input
- **THEN** the file stays unchanged

#### Scenario: Save a variant
- **WHEN** the user selects an existing profile, overrides settings and confirms a save under a different name
- **THEN** the new profile contains the resulting options independently of the original

### Requirement: Store command environment by name

A profile SHALL accept an `env` table mapping variable names to strings. Explicit assignments SHALL override individual names regardless of selector position. Saving SHALL show and store the effective map.

#### Scenario: Override one variable
- **WHEN** the profile has `env = { A = "old", B = "keep" }` and a caller specifies `-e A=new`
- **THEN** the command and a saved copy use A equal to `new` and B equal to `keep`

#### Scenario: Invalid table
- **WHEN** an environment value is a number or a name contains an equals sign
- **THEN** the profile is rejected before box creation
