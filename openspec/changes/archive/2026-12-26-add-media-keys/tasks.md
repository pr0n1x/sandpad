# Tasks

## 1. Grant and private bus

- [x] 1.1 Add the CLI permission, help and editor control. Test CLI, profile and editor round trips with camera and capture grants, including a profile override.
- [x] 1.2 Include the effective permission in the shape. Test automatic separation and named join rejection on a mismatch.
- [x] 1.3 Share managed bus startup across media and capture. Verify private app communication on plain, joined, daemon and root runs, local startup failure and independent capture authorization.
- [x] 1.4 Update README.md and ARCHITECTURE.md. Check the Firefox example, grant scope and startup description against the launcher and editor.

## 2. Playback bridge

- [x] 2.1 Track private names and unique owners. Test initial discovery, late arrivals, replacement, duplicate names across sandboxes and withdrawal on a mock host bus.
- [x] 2.2 Publish filtered state and the three playback controls. Verify routing, property updates and invalidations, rejection of unrelated methods, and absence of metadata and host services in integration tests.
- [x] 2.3 Bound publication, recovery and shutdown. Test host reconnection, slow players, SIGINT and SIGTERM with deadlines and check for stale host names.
- [x] 2.4 Document visible properties and lifecycle in README.md and ARCHITECTURE.md. Compare both with captured mock bus behavior.

## 3. Verification

- [x] 3.1 Run `just p` and confirm all checks pass.
- [x] 3.2 With regular Firefox and a disposable sandbox Firefox on KDE, alternate playback and verify that the desktop can select each player and the hardware key pauses and resumes it. Repeat without the grant to confirm isolation.
