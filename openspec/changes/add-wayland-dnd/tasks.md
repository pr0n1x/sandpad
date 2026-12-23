# Tasks

## 1. Wayland mediation

- [ ] 1.1 Exercise a protocol-aware relay with native clients and a test compositor. Verify object reuse, descriptor ordering, extensions, ordinary input, rendering and clipboard traffic.
- [ ] 1.2 Implement bidirectional mapping for local file URI lists using home and ordered binds. Cover escaped paths, aliases, shadowing, directories, symlink escapes, unrelated same-named files and two participating boxes.
- [ ] 1.3 Implement bounded whole-list validation, move write checks, drop, finish and cancellation. Test early reads, late action changes, mixed selections, concurrent offers and failed moves with one or several files.
- [ ] 1.4 Integrate the owner-managed socket with startup, joins, shutdown and failure cleanup. Add dndwhost to CLI, profiles, editor and shape matching with round-trip tests.
- [ ] 1.5 Update README.md and ARCHITECTURE.md in the implementation commit. Check documented filesystem, protocol, destination and action limits against behavior.

## 2. Verification

- [ ] 2.1 Verify host-to-box, box-to-host and cross-box copy and move with native Wayland clients using disposable files. Check rejected moves preserve sources, no-grant behavior and cleanup on termination.
- [ ] 2.2 Run just p and verify the wayland-dnd delta under strict validation.
