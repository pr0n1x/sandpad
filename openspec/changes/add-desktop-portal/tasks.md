# Tasks

## 1. Identity and private bus

- [x] 1.1 Prove launch attribution for plain, joined, -Z, detached and descendant clients, including reparenting, a replaced Snap target and PID reuse. Deny missing attribution.
- [ ] 1.2 Implement owner-managed startup, local readiness, protected private bus policy, scoped host connections, registration, loss recovery and signal cleanup.
- [ ] 1.3 Implement filtered properties, calls, request and session ownership, unicast signals, cancellation and descriptor validation. Test with two private clients and a mock host bus.

## 2. Capture and grants

- [ ] 2.1 Implement color picking, interactive checks, mapped URIs and private copies. Test localization, concurrent collisions, symlinks, shadowed paths, cancellations and failed writes.
- [ ] 2.2 Relay screencast sessions and PipeWire descriptors. Test transient token scope, mode downgrade, rotation, disconnect cleanup, persistent pass-through and host loss.
- [ ] 2.3 Integrate normalized grants into CLI, profiles, editor and joins. Cover unknown modifiers, redundant permissions and incompatible named joins.
- [ ] 2.4 Update README.md and ARCHITECTURE.md in the implementation commit. Verify examples, limits, lifecycle and failure messages against the code.

## 3. Verification

- [ ] 3.1 Run real sandbox checks for instance hand-off, host unavailability and isolation. Check KDE selection, denial, color, screenshots, stream playback, restoration, and termination with no orphan capture.
- [ ] 3.2 Run just p and verify the desktop-portal delta under strict validation.
