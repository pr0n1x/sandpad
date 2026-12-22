## MODIFIED Requirements

### Requirement: A confinement that cannot be applied ends the run
A run SHALL end with an error and a non-zero status, before the app starts, when a limit the options ask for cannot be applied to the sandbox.

#### Scenario: The user-namespace limit of --snap cannot be set
- **WHEN** a run with `--snap` under `-n` or `-a root` fails to set `user.max_user_namespaces` in the sandbox
- **THEN** sandpad prints `--snap: cannot limit user namespaces in the sandbox`, stops the sandbox it was starting and exits with status 1 without starting the app
