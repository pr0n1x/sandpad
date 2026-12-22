# docker-access Specification

## Purpose

Give all Docker clients in a box consistent bind sources when they use the
sandbox's Docker socket.

## Requirements

### Requirement: Opt-in Docker socket

Sandpad SHALL grant a sandbox-specific Docker Unix endpoint when `-a docker`
is selected on the command line or in a profile, or the system Docker client
is launched directly. The effective grant and daemon endpoint SHALL
participate in sandbox matching.

#### Scenario: An independent client

- **WHEN** a program opens `/var/run/docker.sock` with `-a docker`
- **THEN** it reaches the sandbox proxy and can issue Docker API requests without a Docker executable

#### Scenario: Direct client

- **WHEN** the system Docker client is launched by name or absolute path
- **THEN** the launch uses the same proxy and sandbox identity as with `-a docker`

#### Scenario: Separate grants

- **WHEN** a different program runs without the Docker grant, including a shell with Docker in its arguments or a project executable named `docker`
- **THEN** it receives no Docker socket from this feature and cannot automatically join a Docker-enabled sandbox

### Requirement: Bind source translation

Sandpad SHALL map Docker container create bind sources to the backing paths
of the private home and explicit binds, preserving read-only grants and
rejecting unmapped sources.

#### Scenario: Private project

- **WHEN** an API client requests a bind of a project under the box home
- **THEN** the daemon receives the backing directory in the box for either bind syntax and the original container target

#### Scenario: Explicit read-only share

- **WHEN** the requested source is inside a read-only share under the home
- **THEN** the daemon receives the shared host path with read-only access

#### Scenario: Unsupported source

- **WHEN** a client asks for a bind outside the mapped roots
- **THEN** the proxy returns an error without forwarding the request

#### Scenario: Named volume

- **WHEN** a client requests a named Docker volume
- **THEN** the volume name is preserved

### Requirement: Protocol scope

Sandpad SHALL reject explicit binds exposing the selected Docker daemon socket
and reject nonempty volume driver options. The Docker grant SHALL support
bidirectional streams for Docker attach and warn that clients must be trusted.

#### Scenario: Explicit socket bind

- **WHEN** a run requests Docker access and explicitly shares the daemon socket
- **THEN** the launch fails before the application starts

#### Scenario: Attached terminal

- **WHEN** Docker upgrades an attach request to a bidirectional connection
- **THEN** the client can send input and read the container's output
