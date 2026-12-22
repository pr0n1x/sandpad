# Design

## Context

The Docker grant controls both sandbox startup and which sandbox a command can join.

## Goals / Non-Goals

Match an explicit grant on a direct Docker launch. Keep the saved profile and
the arguments of shells or other launchers independent of the inference.

## Approach

After profile handling and executable lookup, derive the effective Docker
grant once (D1, D2). Use it for helper startup and the endpoint that drives
the environment, proxy and sandbox identity. Preserve other grants.

## Risks / Trade-offs

The proxy grants powerful daemon access to the whole sandbox. System paths
and the selected box must be trusted. Other installations need `-a docker`.
