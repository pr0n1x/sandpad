## Purpose

Let a direct Docker CLI invocation use the same sandbox proxy as an explicit grant.

## MODIFIED Requirements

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
