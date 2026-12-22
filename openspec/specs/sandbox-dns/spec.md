# sandbox-dns Specification

## Purpose

Control the sandbox's system resolver and keep its traffic on the primary link even with multiple interfaces.

## Requirements

### Requirement: Inheritance follows the primary interface
Omitting `--dns` SHALL have the same effect as `--dns inherit`. Plain `-n` SHALL inherit host resolution. With a pinned interface, sandpad SHALL select usable DNS addresses from the first link's resolvectl results, consulting NetworkManager for that link only if no addresses are returned.

#### Scenario: Secondary link has DNS but primary has none
- **WHEN** neither source supplies usable servers for the primary interface
- **THEN** sandpad warns and starts the app with system DNS disabled, even if another link has servers

#### Scenario: NetworkManager supplies the address
- **WHEN** resolvectl reports no addresses and NetworkManager supplies an IPv4 server on the primary link
- **THEN** the sandbox uses that server

### Requirement: Explicit resolver policy
Sandpad SHALL accept `--dns ADDR[,ADDR...]` to use only the listed IP addresses in order and `--dns none` to disable system DNS without a missing-server warning. Resolver policy SHALL participate in sandbox matching and survive saving a launcher.

#### Scenario: Override
- **WHEN** a run lists two DNS servers and the first is unreachable
- **THEN** the system resolver can try the second and receives no other upstream

#### Scenario: Disabled
- **WHEN** a run selects none
- **THEN** the sandbox has no external system resolver and no lookup falls back to the host

### Requirement: Fail closed on pinned networks
With a primary interface specified, system DNS queries SHALL leave only through that interface. Neither inherited nor explicit servers may fall back to the host resolver or another link.

#### Scenario: A secondary route covers the server
- **WHEN** a secondary interface has a more specific subnet route covering a selected DNS server
- **THEN** DNS queries for that server still use the primary interface

#### Scenario: Unreachable server
- **WHEN** a pinned server fails to respond on a single-link or multi-link run
- **THEN** no query goes to the host stub or any secondary interface
