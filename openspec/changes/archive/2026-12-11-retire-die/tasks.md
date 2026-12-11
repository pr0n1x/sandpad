# Tasks

## 1. util

- [x] 1.1 Add `UtilError`; return it from `home()` and `memfd_bind_args` (D2); verify clippy is clean
- [x] 1.2 Pass it on from `rootshim_args`, `owned::args`, `keeper_args` and `ttyexec_args` (D3) and take it into `RunError`; verify clippy is clean
- [x] 1.3 Write out the last `or_warn` call, in `Cleanup::drop`; remove `util::die` and `util::or_warn`; verify by grep that neither name is left in the workspace
- [x] 1.4 Forbid `std::process::exit` in `clippy.toml` (D4); verify that a call added to the library is refused, then remove it
- [x] 1.5 Add the integration test of a run without `HOME` (D5); verify it passes

## 2. The documents

- [x] 2.1 ARCHITECTURE.md ("How a run fails") names `UtilError` and the lint; the `rust-errors` skill no longer names `util::die`; verify by grep

## 3. Verification

- [x] 3.1 `just p` green

## Workflow follow-up

- Archive the change after the user's review; cut its phase and the three before it from PLAN.md, whose table is then empty.
