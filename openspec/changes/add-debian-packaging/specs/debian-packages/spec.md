## Purpose

Install the launcher and its optional desktop and root helpers using APT and support rebuilding the release on Ubuntu.

## ADDED Requirements

### Requirement: Install the release
The packages SHALL install the launcher in the command search path and offer separately installable root helpers and desktop editor.

#### Scenario: Command line only
- **WHEN** a user installs the launcher with required dependencies only
- **THEN** the launcher can print its version and run an offline application

#### Scenario: Additional components
- **WHEN** the matching optional packages are installed
- **THEN** the launcher can find both root helpers and the desktop menu has an editor entry, an icon and a working badge command

### Requirement: Prepare a source upload
Packaging SHALL produce source files for a named Ubuntu series that can be built with installed build dependencies and no network access. The build SHALL leave signing and upload to a separate operation.

#### Scenario: Offline build
- **WHEN** the builder unpacks the source package and builds with an empty Cargo cache
- **THEN** the binary packages are built using the included dependency sources
