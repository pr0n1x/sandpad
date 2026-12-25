## ADDED Requirements

### Requirement: Media player launcher identity

With `mediactl`, Sandpad SHALL expose the effective desktop ID of the player owner's launch as both MPRIS `DesktopEntry` and `Identity`. Otherwise it SHALL use the sandbox label for `Identity` and omit `DesktopEntry`. The player SHALL retain its own unique Sandpad bus name independent of the ID. Private identity claims and launcher paths SHALL stay private.

#### Scenario: Explicit launcher
- **WHEN** a player reports its own name after a launch with `--desktop file:///home/me/Apps/firefox-runet.desktop`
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
