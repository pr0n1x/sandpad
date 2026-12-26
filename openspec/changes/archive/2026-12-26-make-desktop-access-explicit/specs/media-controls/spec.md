# Spec Delta

## MODIFIED Requirements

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
