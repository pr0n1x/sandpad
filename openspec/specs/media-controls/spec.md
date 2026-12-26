# media-controls Specification

## Purpose
Let the desktop discover and control playback in opted-in sandboxes while keeping the host session bus private.

## Requirements

### Requirement: Independent media grant

Sandpad SHALL support `mediactl` in the CLI, profiles and launcher editor. Only a sandbox with the effective grant SHALL publish players. The grant SHALL participate in sandbox matching independently of all capture grants.

#### Scenario: Default isolation
- **WHEN** a player registers in a sandbox with only camera or screen sharing access
- **THEN** Sandpad publishes no player on the host

#### Scenario: Grant round trip
- **WHEN** the editor saves a launcher with `-a camera,mediactl`
- **THEN** it retains both grants and matches the equivalent profile
- **AND** a run with only camera access cannot join that sandbox by name or by default

### Requirement: Desktop player discovery

For a granted sandbox Sandpad SHALL expose distinct MPRIS players for up to 16 live private registrations at a time, including those started by joined commands. It SHALL report playback status and changes so the desktop can select a player. A player losing its name or exiting SHALL withdraw its host registration.

#### Scenario: Another player is waiting
- **WHEN** a seventeenth player registers and one of the first sixteen then releases its name
- **THEN** the waiting player appears on the desktop in the free slot

#### Scenario: Concurrent Firefox instances
- **WHEN** ordinary Firefox and two sandboxes have players with overlapping names
- **THEN** all three are independently discoverable on the host
- **AND** pausing one updates its state alone

#### Scenario: Reuse and restart
- **WHEN** a joined command opens a new window in an existing player
- **THEN** the host still sees one player for that registration
- **AND** a replacement owner cannot receive commands addressed to the retired player

### Requirement: Filtered playback controls

Sandpad SHALL relay only Play, Pause and PlayPause to the selected private player. It SHALL expose only playback status and control availability from that player. Identity and supporting properties SHALL use local values. The grant SHALL provide no access to host services from the sandbox.

#### Scenario: Toggle playback
- **WHEN** a host client sends PlayPause to a playing sandbox player that supports pausing
- **THEN** that player receives one toggle and the host sees its resulting Paused state
- **AND** a second toggle resumes playback

#### Scenario: Private data and unrelated operations
- **WHEN** a player supplies a page title, URL and artwork through properties or signals
- **THEN** none reach the host through the bridge
- **AND** OpenUri, Quit, property writes and arbitrary calls never reach the player
- **AND** the app cannot discover host players through the private bus

### Requirement: Bridge lifetime

Failure to establish local media support SHALL stop a granted launch with a diagnostic. Host bus outages SHALL leave the sandbox running. Sandpad SHALL restore live players when the host bus returns and remove all registrations on sandbox shutdown.

#### Scenario: Host reconnect
- **WHEN** the host bus disappears and one of two private players exits before reconnection
- **THEN** the remaining player is published again with its current state
- **AND** the retired player stays absent

### Requirement: Media player launcher identity

With `mediactl`, Sandpad SHALL expose the effective application ID of the player owner's launch as both MPRIS `DesktopEntry` and `Identity`. Otherwise it SHALL use the sandbox label for `Identity` and omit `DesktopEntry`. The player SHALL retain its own unique Sandpad bus name independent of the ID. Private identity claims and launcher paths SHALL stay private.

#### Scenario: Explicit launcher
- **WHEN** a player reports its own name after a launch with `--app-id file:///home/me/Apps/firefox-runet.desktop`
- **THEN** both host properties equal `firefox-runet`
- **AND** the host sees no track metadata

#### Scenario: A joined launch has a different identity
- **WHEN** a launch with a desktop ID joins a sandbox whose first player has no ID and registers another player
- **THEN** the new player uses its launcher's ID and the original retains its sandbox label with no desktop entry
- **AND** handing a window to the original player leaves its identity unchanged

#### Scenario: Same launcher for two players
- **WHEN** two players use the same desktop ID and the host bus restarts
- **THEN** both reappear with that ID under distinct bus names and can be controlled independently

#### Scenario: No trustworthy attribution
- **WHEN** a private player claims another application's desktop entry and no launcher ID can be verified
- **THEN** playback controls remain available with the sandbox label and no desktop entry

### Requirement: Sandbox media label

The fallback label SHALL be `Sandpad (name)` using the sandbox name from `-z`, then the explicit box name from `-b`. Only the last path component MAY be displayed. Without a usable name the label SHALL be `Sandpad`. Joined players without desktop IDs SHALL share the sandbox label across host reconnections.

#### Scenario: Named sandbox
- **WHEN** a player starts with `-a mediactl -z radio -b runet`
- **THEN** its identity is `Sandpad (radio)` and it has no desktop entry

#### Scenario: Box directory
- **WHEN** a player starts with `-a mediactl -b /home/me/boxes/runet`
- **THEN** its identity is `Sandpad (runet)` and no parent directory appears

#### Scenario: No name
- **WHEN** a player starts with only `-a mediactl`
- **THEN** its identity is `Sandpad` and it has no desktop entry
