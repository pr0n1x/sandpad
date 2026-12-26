# desktop-access Specification

## Purpose
Let each launcher request the desktop resources its application needs and keep unrelated commands isolated from them.

## Requirements

### Requirement: Select desktop resources

By default Sandpad SHALL omit host Wayland, GPU, PipeWire, PulseAudio and appearance mounts and their display or audio connection hints. Sandpad SHALL grant these resources separately through `wayland`, `gpu`, `audio` and `appearance` or together through `desktop`. X11, camera, media controls, portal requests and drag translation SHALL remain independent. Explicit binds and whole-device access through USB retain their existing scope.

#### Scenario: Command line tool
- **WHEN** a caller launches without grants on a machine without a Wayland socket or GPU
- **THEN** the launch succeeds with private runtime and device directories

#### Scenario: Audio alone
- **WHEN** a caller grants audio
- **THEN** available PipeWire and PulseAudio endpoints are mounted without adding Wayland, GPU or toolkit files

#### Scenario: Desktop application
- **WHEN** a caller grants desktop
- **THEN** the application receives Wayland, GPU, available audio sockets and read-only host appearance settings

### Requirement: Resolve permission implications

Sandpad SHALL expand grants transitively after profile overrides. The editor SHALL show implied access and its source. Saving SHALL preserve the requested bundle or individual grants without adding implied permissions. Sandbox compatibility SHALL depend on effective access and the granted Wayland endpoint. A restricted command SHALL never join a sandbox with implicit desktop access.

#### Scenario: Equivalent permissions
- **WHEN** one invocation uses desktop and a second uses wayland,gpu,audio,appearance
- **THEN** otherwise compatible commands can share the same sandbox

#### Scenario: Profile override
- **WHEN** an audio-only CLI selection replaces a desktop profile
- **THEN** the command cannot join the named desktop sandbox and saving the override retains only audio

#### Scenario: Removing a bundle
- **WHEN** a user explicitly selects audio, enables desktop and disables desktop again
- **THEN** the editor keeps audio selected and clears resources implied only by desktop
