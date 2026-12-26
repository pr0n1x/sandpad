# desktop-portal Specification

## Purpose

Let sandboxed apps request screen sharing, screenshots and color selection while keeping their private session bus and limiting host access to explicit grants.

## Requirements

### Requirement: Independent effective grants

Sandpad SHALL support `colorpick`, `screenshot`, `screenshot:noninteractive`, `screencast` and `screencast:persistent` in the CLI, profiles and editor. Each family implies the preceding levels within that family. Effective grants SHALL determine default and named zygote compatibility.

#### Scenario: Equivalent settings
- **WHEN** a launcher requests `-a screenshot,colorpick` and another requests `-a screenshot`
- **THEN** they can join the same otherwise compatible sandbox
- **AND** neither gets ScreenCast access

#### Scenario: Different authority
- **WHEN** one invocation requests persistent screencasting and another only transient screencasting
- **THEN** they use distinct default zygotes and cannot share a named zygote
- **AND** neither grant permits screenshotting or color selection

### Requirement: Scoped bridge

Sandpad SHALL keep private application communication available. Only granted methods, supporting properties and the caller's own requests, sessions, results and stream descriptors SHALL cross the bridge. Failure to initialize a requested local bridge SHALL prevent startup. Host portal availability SHALL be checked lazily.

#### Scenario: Host unavailable
- **WHEN** an app launches before the host portal becomes available
- **THEN** the app runs, unavailable requests fail and later requests can succeed after recovery

#### Scenario: Local failure
- **WHEN** Sandpad cannot provide the requested private portal endpoint
- **THEN** it reports the error and does not launch the command

#### Scenario: Unrelated access
- **WHEN** a client asks for the host permission store, RemoteDesktop, another client's session or a different host service
- **THEN** the bridge gives it no access

### Requirement: Launcher attribution

Descendants SHALL inherit their launcher's identity. An explicit `--app-id` SHALL register the effective ID before the first portal request on a host connection. On failure Sandpad SHALL reject the request and report the error. Without this option it SHALL omit registration. Neither identity SHALL affect sandbox matching.

#### Scenario: A second launcher
- **WHEN** a joined launch hands work to a running instance
- **THEN** the instance's requests retain its original identity and a separate app uses its own launch identity

#### Scenario: Unusable registration
- **WHEN** the host cannot register an explicit ID
- **THEN** the application keeps running and the failed request is never retried anonymously

### Requirement: Screenshot request policy

Sandpad SHALL permit PickColor with any color or screenshot grant. Screenshot SHALL require at least `screenshot`. A missing or false interactive flag SHALL require `screenshot:noninteractive`. Disallowed requests on the bridge SHALL return NotAllowed. Host denials and cancellations SHALL be honored.

#### Scenario: Interactive only
- **WHEN** a client with only `screenshot` omits interactive
- **THEN** the request fails before host capture and the client may still request an interactive screenshot

#### Scenario: Color only
- **WHEN** only `colorpick` is granted
- **THEN** a successful picker request returns its color and Screenshot is denied

### Requirement: Usable screenshot results

Sandpad SHALL return a mapped URI to a readable original when possible. Otherwise it SHALL copy the file under the corresponding private home or private /tmp path, creating directories as needed. For other locations it SHALL use Screenshots under the box's configured pictures directory, the host pictures directory translated into the box home, or ~/Pictures, in that order. Host originals and existing destination files SHALL remain intact.

#### Scenario: Read-only mapping
- **WHEN** a read-only share exposes the same screenshot at a translated path
- **THEN** the app receives that path as a URI and no duplicate is made

#### Scenario: Collision
- **WHEN** a private destination already has `shot.png` and `shot (1).png`
- **THEN** the copy uses `shot (2).png` if free and concurrent requests cannot overwrite one another

#### Scenario: Private temporary screenshot
- **WHEN** the host returns an inaccessible `/tmp/shots/a.png` and the private path is free
- **THEN** the app can read its own `/tmp/shots/a.png` until the sandbox exits

#### Scenario: Localized fallback
- **WHEN** an inaccessible file is outside home and /tmp, the box has no pictures setting and the host uses `$HOME/Изображения`
- **THEN** the copy goes under `~/Изображения/Screenshots/` in the box

### Requirement: Screencast lifetime

Sandpad SHALL support creating, selecting, starting and opening authorized PipeWire streams, plus cancellation and close. Disconnecting a private client SHALL close its active sessions immediately. Transient restoration SHALL be scoped to its zygote and desktop ID or, without one, its absolute invocation path after PATH lookup with symlinks preserved.

#### Scenario: Restart during a zygote
- **WHEN** the client disconnects and a new process with the same identity presents its valid transient token in the same zygote
- **THEN** the old live capture has ended and the new process may request restoration

#### Scenario: Snap revision
- **WHEN** the revision behind a stable `/snap/firefox/current/...` launch path changes
- **THEN** the internal restoration key remains the same

### Requirement: Enforce persistence limits

Sandpad SHALL cap requested persistence at mode 1 for `screencast`, strip tokens outside the current transient scope and let the user make a fresh selection. With `screencast:persistent` it SHALL forward requested modes and tokens unchanged under host policy. Sandpad SHALL keep no permanent token database.

#### Scenario: Previous approval
- **WHEN** an app with only `screencast` requests mode 2 using a previous zygote's token
- **THEN** the host receives mode 1 without the supplied token

#### Scenario: Persistence is optional
- **WHEN** an app requests no persistence with either screencast grant
- **THEN** Sandpad does not enable persistence
