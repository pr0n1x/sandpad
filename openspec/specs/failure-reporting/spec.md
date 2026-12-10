# failure-reporting Specification

## Purpose
What a run of sandpad does when one of its own steps fails: which failures end the run before the app starts, and which are reported on stderr while the run goes on.

## Requirements

### Requirement: A confinement that cannot be applied ends the run
A run SHALL end with an error and a non-zero status, before the app starts, when a limit the options ask for cannot be applied to the sandbox.

#### Scenario: The user-namespace limit of --snap cannot be set
- **WHEN** a run with `--snap` under `-n` or `-p root` fails to set `user.max_user_namespaces` in the sandbox
- **THEN** sandpad prints `--snap: cannot limit user namespaces in the sandbox`, stops the sandbox it was starting and exits with status 1 without starting the app

### Requirement: A step the run goes on without is reported
When a step that the app can start without fails, sandpad SHALL print one line on stderr naming the step and the error, and SHALL go on with the run.

#### Scenario: The sandbox cannot be recorded
- **WHEN** the entry that lets later runs join the sandbox cannot be written
- **THEN** sandpad prints that the sandbox could not be recorded and that later runs will not join it, and starts the app

#### Scenario: The resolver file cannot be written
- **WHEN** the sandbox's `resolv.conf` cannot be written under `-n`
- **THEN** sandpad prints `cannot write the sandbox's resolv.conf` with the error, and starts the app

### Requirement: An expected absence is not reported
A removal that finds nothing to remove, and a directory to create that already exists, SHALL NOT produce a message.

#### Scenario: A stale file is already gone
- **WHEN** a run removes a file of an earlier run that no longer exists
- **THEN** nothing is printed for it

### Requirement: System files of a box are labelled root's or tried again
Before a box's system layers are mounted, every file and directory in them that carries no owner record SHALL be recorded as root's with its real mode, read-only ones included. When some cannot be recorded, sandpad SHALL say how many and name the first, and the next run SHALL try them again.

#### Scenario: A read-only file
- **WHEN** a box's system layer holds a mode-444 file with no owner record
- **THEN** after the run's setup the file is recorded as `0:0` with mode 444 and is still mode 444 on disk

#### Scenario: A file that cannot be labelled
- **WHEN** recording the owner of a file fails
- **THEN** sandpad prints the number of files left unlabelled and the first one with its error, and the next run examines the box's system files again

### Requirement: A detached run that cannot be confirmed is a failure
`--detach` SHALL exit with a non-zero status when it cannot tell whether the detached run started.

#### Scenario: The report of the detached run cannot be read
- **WHEN** reading the detached run's start report fails
- **THEN** sandpad prints that it cannot tell whether the detached run started and exits with status 127

### Requirement: A run that fails undoes what it set up
A run that fails after it has set something up SHALL, before it exits, release the box's system layers when no other sandbox uses them, remove the files it created for itself, and hand the terminal back to the group that had it.

#### Scenario: A failure after the layers are mounted
- **WHEN** a run with `--root` mounts the box's system layers and then fails because `XDG_RUNTIME_DIR` is not set
- **THEN** sandpad prints `XDG_RUNTIME_DIR is not set`, exits with status 1, and nothing is left mounted under the box

### Requirement: A failure is one line and a status
A run that fails SHALL print one message on stderr, `sandpad: ` followed by what it was doing and, after `: `, the cause when there is one, and SHALL exit with status 1. A usage error SHALL be printed as the option parser words it and exit with status 2.

#### Scenario: A failure with a cause
- **WHEN** a `-Z` run cannot create the daemon's log file
- **THEN** sandpad prints `sandpad: cannot open <path>: <the system's error>` and exits with status 1

#### Scenario: A usage error
- **WHEN** sandpad is run with an option it does not have
- **THEN** it prints the parser's message with the usage line and exits with status 2
