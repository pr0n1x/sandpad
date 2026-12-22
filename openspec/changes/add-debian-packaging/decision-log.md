# add-debian-packaging

## D1 (2026-12-23) — Package the three workspace components

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** What should a minimal installation include?
- **Decision:** Split out sandpad-askroot and sandpad-ui. Keep the helper executables in the launcher's libexec search path.
- **Alternatives:** A single package pulls desktop dependencies onto headless installations.
- **Consequences:** Users can install optional features separately.

## D2 (2026-12-23) — Build a source package for Ubuntu

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** Which environment should the first upload support?
- **Decision:** Target Ubuntu 26.04 Resolute on amd64. Include locked Rust dependency sources in the upstream tarball. Prepare unsigned artifacts separately from publication.
- **Alternatives:** Uploading local binaries would not provide source for Launchpad builders. Network-dependent Cargo builds cannot be reproduced offline.
- **Consequences:** The initial source upload is larger. Each new upstream release needs its own tarball.

## D3 (2026-12-23) — Use the versioned Ubuntu compiler

- **Status:** accepted
- **Decided by:** agent (assumption for review)
- **Question:** Which toolchain should the build use?
- **Decision:** Request rustc-1.97 and cargo-1.97 from Resolute updates and use their binary directory for the build.
- **Alternatives:** The unversioned Rust 1.93 compiler failed on gpui-pre's use of std::hint::cold_path. Patching the dependency would change the upstream release.
- **Consequences:** The builder needs the Ubuntu updates or security pocket and universe.
