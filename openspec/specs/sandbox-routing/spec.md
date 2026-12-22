# sandbox-routing Specification

## Purpose

Let a sandbox use a tunnel that has no default route on the host while preserving host routing policy.

## Requirements

### Requirement: Independent default routes
Sandpad SHALL accept one IPv4 gateway via `--ip-route` and one IPv6 gateway via `--ip6-route` on the first named interface. Each supplied gateway SHALL be treated as directly reachable while preserving addresses and prefixes. Unspecified families SHALL retain inherited routing. The host's routes and policy rules SHALL remain unchanged.

#### Scenario: An off-subnet gateway
- **WHEN** a tunnel with 10.9.0.2/32 and no host default through it is used with `--ip-route 192.0.2.1`
- **THEN** the sandbox retains the /32 and has an IPv4 default via 192.0.2.1 through the tunnel

#### Scenario: Two requested families
- **WHEN** a dual-stack interface is selected with `-6 --ip-route 192.0.2.1 --ip6-route fd00::1`
- **THEN** the sandbox uses the requested default for each family and no inherited default competes with it

#### Scenario: No gateway
- **WHEN** an interface with no default is selected without a gateway
- **THEN** no default is invented

### Requirement: Enforce requested routing
Sandpad SHALL reject an IPv6 gateway without `-6` as a usage error. If any requested route cannot be installed it SHALL report the failure and stop before the app starts.

#### Scenario: IPv6 disabled
- **WHEN** a run requests `--ip6-route fd00::1` without `-6`
- **THEN** it exits with status 2 and identifies the missing option

#### Scenario: Only one family succeeds
- **WHEN** one requested route succeeds and the other fails
- **THEN** the run exits unsuccessfully and the command never executes

### Requirement: Constrain egress to the selected interface
Each named interface SHALL carry its own outbound traffic on the corresponding host interface. Further interfaces SHALL keep only non-default routes. Route choices SHALL participate in sandbox matching and survive saving a launcher.

#### Scenario: Host policy conflicts with the sandbox
- **WHEN** a more specific sandbox route selects a secondary link and ordinary host routing selects another link
- **THEN** that traffic goes through the secondary link or fails and the first link retains the default

#### Scenario: Different gateways
- **WHEN** a named join requests a different gateway
- **THEN** the run reports a shape mismatch
