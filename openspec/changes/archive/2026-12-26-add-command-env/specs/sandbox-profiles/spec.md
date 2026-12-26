## ADDED Requirements

### Requirement: Store command environment by name

A profile SHALL accept an `env` table mapping variable names to strings. Explicit assignments SHALL override individual names regardless of selector position. Saving SHALL show and store the effective map.

#### Scenario: Override one variable
- **WHEN** the profile has `env = { A = "old", B = "keep" }` and a caller specifies `-e A=new`
- **THEN** the command and a saved copy use A equal to `new` and B equal to `keep`

#### Scenario: Invalid table
- **WHEN** an environment value is a number or a name contains an equals sign
- **THEN** the profile is rejected before box creation
