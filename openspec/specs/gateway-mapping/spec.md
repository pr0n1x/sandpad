# gateway-mapping Specification

## Purpose

Choose whether connections to the gateway address can be translated to host loopback.

## Requirements

### Requirement: Independent mapping switch
Sandpad SHALL preserve normal gateway mapping by default. With `--no-map-gw`, connections addressed to the gateway SHALL keep their destination. The flag SHALL work independently of custom gateways, affect sandbox matching and survive saving a launcher.

#### Scenario: Explicit opt-out
- **WHEN** a process connects to the gateway in a sandbox using `--no-map-gw`
- **THEN** the gateway address is used directly and traffic to other destinations can still use the gateway as a next hop

#### Scenario: Default
- **WHEN** an unpinned network with a mapped gateway is started without the flag
- **THEN** an application can use the gateway to reach a service listening on host loopback
