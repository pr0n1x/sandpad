# wayland-dnd Specification

## Purpose

Let users drag reachable files between native Wayland apps while preserving the box's existing filesystem restrictions and the requested action.

## Requirements

### Requirement: Opt-in file translation

Sandpad SHALL enable native Wayland file drag translation through `-a dndwhost` in the CLI, profiles and launcher editor. The grant SHALL affect sandbox matching. Translation SHALL imply Wayland via the relay. The direct socket SHALL be mounted only with Wayland access and no translation. Translation SHALL leave clipboard and unrelated non-file transfers unchanged.

#### Scenario: Explicit grant
- **WHEN** a caller requests translation for a running named sandbox without it
- **THEN** the join fails with an option mismatch

#### Scenario: Clipboard
- **WHEN** a user copies the text of a file URI through the clipboard with the grant enabled
- **THEN** the text remains unchanged

### Requirement: Same object in both views

For local file URI drops Sandpad SHALL translate paths in either direction using existing home and share mappings. The result SHALL identify the same accessible file or directory, respecting symlinks, aliases, overlapping mounts and access restrictions. Translation SHALL add no mounts and create no file copies itself. Cross-box translation SHALL require both boxes to participate.

#### Scenario: Host home hidden
- **WHEN** the box has a different file at the same home-relative path and no mapping exposes the host original
- **THEN** the host file drop is rejected

#### Scenario: Outbound box file
- **WHEN** a user drags a box home file to a host client
- **THEN** the host receives the path to the box's backing file with URI escaping preserved

#### Scenario: Between two boxes
- **WHEN** two participating boxes can access a shared directory under different aliases
- **THEN** a drop from the first identifies the same directory in the second

#### Scenario: Symlink escape
- **WHEN** a directory entry is a symlink whose target is unreachable in the receiving view
- **THEN** the drop is rejected

### Requirement: Whole selection and move policy

Sandpad SHALL validate the whole selection before delivering any translated items. A move SHALL require write access to every dragged item and its parent in both mapped views. If access or translation fails, Sandpad SHALL reject the entire operation and SHALL neither downgrade the move to a copy nor signal successful completion.

#### Scenario: One item on a read-only share
- **WHEN** the requested move contains one file under a read-only mapping
- **THEN** the move is rejected even if the same file could be copied

#### Scenario: Mixed selection
- **WHEN** any item is inaccessible or one item in a move fails its write check
- **THEN** no subset of the selection is delivered

#### Scenario: Readable source
- **WHEN** a copy is requested and every item is readable through a read-only mapping
- **THEN** the mapped selection is delivered for the receiving app to copy
