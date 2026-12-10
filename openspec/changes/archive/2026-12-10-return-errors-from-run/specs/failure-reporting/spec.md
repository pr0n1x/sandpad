# Spec Delta

## ADDED Requirements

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
