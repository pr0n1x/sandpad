# Tasks

## 1. The convention's text

- [ ] 1.1 Write `.agents/skills/rust-errors/SKILL.md` for sandpad per the design ("The typed side", "The edge") with its `.claude/skills` link; verify it names no Tokio, tracing or client API, forbids `context`, says when a variant takes `#[from]` and when `map_err`, and states the forked-child case
- [ ] 1.2 Write `.agents/skills/rust-code-style/SKILL.md` and `rust-testing/SKILL.md` adapted per D9, with their links; verify each rule in them holds for the workspace as it is built
- [ ] 1.3 Add the "Rust skills" table and the always-on rules to AGENTS.md; verify the skill names match the directories

## 2. The children

- [ ] 2.1 Capture `return-errors-from-run` with its proposal and design (`RunError`, the statuses, `main`); verify `openspec list` shows it with no tasks
- [ ] 2.2 Capture `type-box-errors`, `type-join-errors` and `type-net-errors`, each with its proposal and a design that names its enum's variants, its `die` sites, its forked-child exits and the `Drop`s on its return paths; verify the sites listed match a grep of the modules
- [ ] 2.3 Capture `type-askroot-errors` and `type-ui-errors` with proposal and design; verify the same way
- [ ] 2.4 Capture `retire-die` with proposal and design; verify it lists the helpers and their remaining callers

## 3. The documents

- [ ] 3.1 Add to ARCHITECTURE.md the section on how a failure reaches the exit status, stated as the result with no decision in it; verify it is linked from the contents list
- [ ] 3.2 Add the seven phases to PLAN.md with their waves; verify the table matches the design's

## 4. Verification

- [ ] 4.1 Every section of design.md has the home its map names; `just p` green

## Workflow follow-up

- Archive the change after the user's review, before `return-errors-from-run` is opened.
