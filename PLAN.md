# sandpad — implementation plan

What gets built, in what order, and what is left. What the project is and
how its parts fit is [ARCHITECTURE.md](./ARCHITECTURE.md); its behaviour is
specified under `openspec/specs/`. A phase is one OpenSpec change; phases of
one wave run in parallel. A phase that is finished is cut from this file.

## Phases

| wave | change | builds | needs |
|---|---|---|---|
| 1 | `ai-harness-cage` | `--timezone`/`--tz`: the sandbox's own time zone; `--ip-route`: a route of the user's choosing inside, e.g. a WireGuard link as the main route | — |
