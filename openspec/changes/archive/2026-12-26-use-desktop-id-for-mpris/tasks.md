# Tasks

## 1. Launcher attribution and player publication

- [x] 1.1 Share launch registration with media control, covering initial, joined and daemon launches. Test an identified join into a generic sandbox and verify that media alone exposes no capture endpoint.
- [x] 1.2 Match each private owner to its launch and publish the root properties. Test Get, GetAll and introspection for explicit IDs and generic fallback, including a false private identity.
- [x] 1.3 Extend the media integration fixture to verify independent control for duplicate desktop IDs, identity retention on handoff and reconnect, and fresh attribution on owner replacement. Run the existing media and capture tests.
- [x] 1.4 Update README.md and ARCHITECTURE.md alongside the implementation. Check the launcher example, scope prerequisites, metadata restrictions and attribution flow against the code.

- [x] 1.5 Publish a sandbox label when the desktop ID is unavailable. Test name precedence, directory privacy, the unnamed default and host reconnection. Verify the README and architecture match.

## 2. Verification

- [x] 2.1 Run `just p` and confirm all checks pass.
- [x] 2.2 Launch a disposable sandbox with `--desktop firefox-runet.desktop -a mediactl`. Check the two host properties, empty metadata and play/pause, then verify the generic case in a separate launch.
- [x] 2.3 Repeat `just p` and verify the named fallback and explicit ID with a running sandbox.
