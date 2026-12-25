# Task workflow

How a piece of work moves from an idea to a merged commit: the OpenSpec
change that specifies it, the branches, the commits, and — when a task is
split across agents — the multi-agent rules.

The rules here are the same in every project. A project's own values — its
base branches, where its worktrees live, what a fresh worktree needs, where
its architecture and docs are — sit in `openspec/config.yaml`; read it
alongside this guide.

## The change: `backlog → in work → archive`

A task is one [OpenSpec](https://github.com/Fission-AI/OpenSpec) change,
`openspec/changes/<change>/`, named in verb-led kebab-case
(`add-pool-registry`). The folder and the name stay with the task through
every state, and its branches and worktrees are named after it.

| state | how it is recognised | meaning |
|---|---|---|
| backlog | the change has no `tasks.md` (`openspec list` shows `No tasks`) | captured, not yet specified — a title and the reason are enough; a design change's child also has its proposal and design |
| in work | the change has a `tasks.md` and is not both complete and merged | specified, with work or integration still pending |
| archive | the change is complete and merged into `develop` | finished, even if spec synchronization and artifact relocation are pending |

- Capturing an idea is `openspec new change <change> --description
  "<reason>"`, committed on `develop` like any other change — the
  backlog is the same from every worktree. A design change captures the
  changes it specifies with their proposal and design as well (see
  "Design changes").
- Specifying it is `/opsx:propose <change>`, which continues the existing
  change and writes its artifacts.
- The change folder **is the spec**: `proposal.md` (why, what changes),
  `decision-log.md` (every decision, dated and numbered `D1`, `D2`, …: who
  made it, the question, the alternatives rejected, the consequences),
  `design.md` (goals, non-goals — the out-of-scope list — and the approach,
  citing the log by id), `specs/**` (the requirement deltas) and `tasks.md`
  (progress, kept current while the work runs). Anything a reviewer or a
  later reader would otherwise have to infer from the diff belongs here.
- The decision log is **append-only**: a changed decision is a new entry
  that supersedes the old one, never an edit. Questions and their answers
  are recorded there, so the discussion survives the session, and an
  agent's own assumption is marked as one, so the review knows what the
  user decided and what still needs their word. A decision made while
  implementing is appended before the task it affects is ticked.
- A decision log is **read by entry, never whole**. Implementing a change,
  or opening the phase of a design change's child, starts from the
  change's own `design.md`, the specs and interface definitions it points
  at, and `tasks.md`: the design is the current state and nothing in it
  is superseded. An entry is opened for its reasoning or
  its rejected alternatives, by the id the design cites, with
  `just decision <change> <id>...` — together with every later entry its
  Status names, since an entry is never edited and may no longer hold as
  written. `just decisions <change>` surveys a log: each entry's heading
  and its Status line. Whoever appends an entry lists the
  log first and opens the entries the new one supersedes. The whole log is
  read only when the user asks for it.
- The proposal lands on `develop` **before** any task branch is cut,
  so every worktree starts from the spec.
- A change that alters no behaviour (tooling, a refactor, docs) sets
  `skip_specs: true` in its `.openspec.yaml`. Specs are written for what
  a change touches; nothing is back-filled for code that is not changing.
- A follow-up or a fix is a new change; its proposal links the parent.
- **A completed change merged into `develop` is considered archived.**
  Verify completion from its tasks and required checks, and integration
  from Git history. A folder still under
  `openspec/changes/` does not keep completed, merged work active.
  Run `/opsx:archive <change>` (`openspec archive <change> --yes`) on
  `develop` to fold its requirement deltas into
  `openspec/specs/` and move its artifacts to
  `openspec/changes/archive/YYYY-MM-DD-<change>/`. Handle changes one at a
  time so overlapping requirements are reconciled. Direct commits on
  `develop` still need explicit approval. Merging partial work does not
  archive a change.

### The OpenSpec tooling

- The CLI is `@fission-ai/openspec`, installed at the version the generated
  skills record (`generatedBy` in `.claude/skills/openspec-*/SKILL.md`):
  `npm install -g @fission-ai/openspec@<version>`. `just spec-check`
  validates the project schema, the specs and every change that has a
  `tasks.md` (which must carry its `decision-log.md`), and is part of
  `just p`; a backlog change is exempt until it is specified.
- The workflow schema is the project's own:
  `openspec/schemas/spec-driven-decisions/` is the package's `spec-driven`
  forked with `openspec schema fork`, plus the `decision-log` artifact
  (written after the proposal, before the design). `openspec/config.yaml`
  names it as the default and each change's `.openspec.yaml` records it;
  the generated skills take the artifact set from the CLI, so they need no
  edit for it.
- `.opencode/skills/openspec-*/` and `.opencode/commands/opsx-*.md` (and
  their `.claude/` and `.agents/` counterparts) are generated by the CLI
  and never edited by hand. The commands in this guide are written in
  Claude Code's spelling, `/opsx:propose`; opencode's is `/opsx-propose`. Project tailoring goes into
  `openspec/config.yaml` (`context`, per-artifact `rules`, per-operation
  `guidance`).
- Upgrading: install the new version, run `openspec update`, and commit
  what it regenerates. The forked schema is a copy, so an upgrade also
  diffs `openspec/schemas/spec-driven-decisions/` against the package's
  `schemas/spec-driven/` (the version it was forked from is in the
  schema's description) and ports what changed, then bumps that version.

## Design changes

Not every change lands code. A **design change** settles how something is
built before anything is built, and hands the result to the changes that
build it. It is a change that describes other changes. It uses the same
schema and passes through the same states; what differs is where its
output goes.

A design holds several kinds of content, and each has one home. A design
change writes each kind into its home, all on `develop`:

- **How parts relate — a requirement spec.** A design that covers several
  changes, crates, services or other separate parts — a contract between
  two programs, a rule every store obeys, an order that holds across
  parts — is written as requirement deltas in the design change's
  `specs/**` and merged into `openspec/specs/` when it is archived, like
  any change's. The capability is named for the relation it governs, never
  for one of the parts, and its requirements state behaviour observable at
  the boundary between parts. It is binding from the moment it is merged:
  a child that needs it otherwise changes it with a delta of its own and
  an entry in its own log.
- **What one part does — the design of the child that builds it.** Every
  change the design specifies is captured with its `proposal.md` and its
  `design.md`. The child's design states its own part, cites the design
  change's log by change name and entry id, and points at the relation
  specs and the interface definitions for what it shares with other
  parts; it restates neither. A captured child has no `tasks.md`, so it
  is backlog; opening its phase is `/opsx:propose`, which continues the
  change and writes its requirement deltas and its tasks.
- **A wire format or an API — an interface definition, in its native
  format, under `api/`**: `api/<name>.openapi.yaml` for an HTTP service,
  `api/<name>.proto` for a gRPC service, an SBE schema for a binary wire,
  whatever a boundary needs. The project is spec-first — the definition is
  the source of truth and the code is generated from it — so the
  definition is the design's output, not the implementation's. It is
  lintable before any code exists (`buf lint`, an OpenAPI validator) and
  its lint joins `just p` when the file lands. An implementing change
  edits a definition only for what it builds, and a change to the contract
  itself is a new entry in a decision log, never a silent edit.
- **What the system is, in brief — ARCHITECTURE.md.** The short account
  an agent reads before it starts work: the parts, what each is for and
  how they fit. A design change revises it to state the result, with no
  decision in it, and leaves the binding detail to the specs.
- **What gets built, in what order — PLAN.md.** A design change adds the
  phases of its children. PLAN.md is a plan and holds no design; a phase
  that is finished is cut from it.
- **Why — the decision log.** The reasoning, the alternatives rejected,
  the arithmetic behind a conclusion stay in the entry that used them;
  only the conclusion is stated where it binds. The log is the authority
  the children cite by id, so a child never re-derives a decision the
  design made; it supersedes one only in its own log, naming the entry. A
  child opens the entries its design cites, by id; it does not read the
  design change's log whole.

The design change's own `design.md` states the whole once, for the
review, and ends with a map: each of its sections and the home it was
written to.

**A spec may lead the code.** A requirement states the agreed behaviour,
and a design change merges it before any child has built it. Whether it
is built is read from PLAN.md, whose open phases name what is left.

What a design change does not deliver:

- **Code**, generated stubs, migrations, configuration — the children's.
- **`README.md`**. It describes the program as it runs and changes in the
  commit that changes the code. A design change has no code, so it
  leaves the README alone.

**The archive is never a working document.** A completed design change is
considered archived when merged into `develop`, like any change.
Finish its archive housekeeping before its first child's phase opens.
Check the map in its `design.md` to verify every section has a home above.
What stays behind in the archive is history: the reasoning in the log.
Nothing a later change needs in order to be designed or built may have
its only copy there. A question that reopens after archiving is a new
change, which may be a design change again.

Its `tasks.md` is therefore short and concrete: the relation specs, the
interface definitions, the children's proposals and designs,
ARCHITECTURE.md, PLAN.md, verification, archive.

A design change is recognised by its proposal, whose "What Changes" says
it is one and lists the children it captures, and by having no code in
its tasks. It sets `skip_specs: true` only when it settles nothing that
several parts share.

## Branches

Two kinds of branch exist, with different rules:

- **Base branches**: `main` and `develop`. Owned by the orchestrator.
  Work lands on `develop`; `main` is what is released, and only follows
  `develop` (see "Commits").
- **Task branches**: `task/<change>/<subtask>`, one per subtask, each in its
  own worktree (see "Multi-agent execution"). When a task needs a branch of
  its own — several subtasks integrated before anything reaches a base
  branch, or the drift case below — it is `task/<change>/main`; a bare
  `task/<change>` cannot coexist with `task/<change>/…` refs, hence the
  suffix.
- **A subtask branch starts from `task/<change>/main` when that branch
  exists**, otherwise from the tip of `develop` work lands on. The
  worktree script does this on its own; a branch made by hand follows the
  same rule.

**Base branch drift.** If `main` is ahead of `develop`, the work stops
until that is resolved — or the orchestrator opens the task-level branch
`task/<change>/main` and continues there. **Which branch it is created from
is the user's call**: ask before creating it.

**Completed-task cleanup.** Once a task is complete and its work has been
merged into `develop`, remove its worktree and local task branch.
Verify that all work has landed and preserve any uncommitted changes or
needed local files before removal. Keep worktrees and branches for tasks
still in progress, even when their current commits have already landed.

## Commits

Verify completion from tasks and required checks, and integration from Git
history. A commit message or folder location alone does not establish
completion. Partial work may land on `develop` with `just p` green and
the incomplete part inert until a later commit completes it.
There is no commit prefix for unfinished work and no later rewrite of
history to remove one.

**On a base branch** (`main`/`develop`):

- **A completed task from its own branch and worktree may land on `develop`
  without another user approval, after squashing it into one commit.** Verify
  completion against its specified task or subtask scope and required checks.
  Rebase its unlanded work onto current `develop`, resolve conflicts, squash
  that work into one meaningful commit, and run `just p` on the final result.
  Fast-forward `develop` with `git merge --ff-only`, verify integration and
  perform completed-task cleanup. Never rewrite landed history.
  A completed subtask may land while its parent change remains in progress.
  The unfinished parent stays open.
- **Direct commits on `develop`, integration of unfinished work, and every
  advance of `main` still require explicit user approval.** Stage
  and propose, then wait for the go-ahead. The completed-task exception is
  not permission for checkpoints or unrelated changes on a base branch.
  Commit subjects describe what the change does.
- History is linear. The orchestrator integrates a task branch by rebasing
  it onto the tip of the base branch (or of the task-level branch) and
  fast-forwarding (`git merge --ff-only`) — never a merge commit. Published
  history is never rewritten.
- **Nothing is committed on `main`, and `main` only moves onto a commit
  the user has signed.** Commits on `develop` and on task branches carry
  no signature, so no agent ever needs the user's key. Right before `main`
  is fast-forwarded, the user signs the tip of `develop` — `git commit
  --amend --no-edit -S` while it is unpushed, a signed release commit
  otherwise — and that one signature vouches for the history under it.
  `just main-ff` checks the tip and fast-forwards; the
  `reference-transaction` hook in `.githooks/` (enabled once per clone
  with `just git-hooks`) refuses every other way of moving `main` onto an
  unsigned commit. Signing is the user's act: an agent never passes `-S`
  and never works around the hook.
- **A release is made from `main` only.** The version commit is made on
  `develop` like any other, signed by the user and fast-forwarded to;
  the tag, the crates.io publish (`just publish`, which refuses any
  other branch, an unsigned tip and a dirty tree) and the GitHub release
  are then made from the checkout of `main`, on the commit `main` points
  at.

**On any other branch** (task branches in worktrees):

- Agents are autonomous there: they commit as they go, as many commits as
  they like, with plain subjects and no per-commit approval. `just p` must
  be green before a subtask is reported finished.

**Always** (both kinds of branch): nothing is pushed, tagged, published
or released without the user. Integrated work sits on `develop` until
the user says to release it. Never `--no-verify`, never AI attribution in a message
(see AGENTS.md, "Git & commits").

## Multi-agent execution (parallel worktrees)

When a task is split across agents working in parallel, each in its own
worktree, integrated by an orchestrator:

- **Specify every subtask fully before work starts** — goals, decisions,
  and what is out of scope, in the change. `tasks.md` carries one group per
  subtask, naming the tree it owns, its wave and its branch. An agent that
  has to guess produces a plan the reviewer then has to undo.
- **Partition by file ownership.** Each subtask names the tree it owns and
  the agent stays inside it. A change that has to reach outside goes back
  to the orchestrator instead of being made unilaterally — that is what
  keeps the integration mechanical.
- **The change folder is open to an agent; integrating it is the
  orchestrator's job.** An agent may edit any file under
  `openspec/changes/<change>/` in its own worktree and branch, and the
  orchestrator merges those edits into the change when it integrates the
  branch. The agent keeps that merge cheap: files common to the whole
  change (`proposal.md`, `design.md`, shared spec deltas, other subtasks'
  groups in `tasks.md`) are touched only when strictly necessary, or when
  this agent's subtask is responsible for that exact part of the common
  spec.
- **Sequence overlapping subtasks into waves.** Two subtasks editing the
  same crate run one after the other: running them together buys nothing
  and costs a conflict. A later wave branches from the integrated result,
  so nothing is written twice.
- **One branch per subtask** (`task/<change>/<subtask>`), all of a wave
  branched from the same commit. Worktrees live in the sibling
  `<project>-worktrees/`, each folder named after its branch with the
  slashes flattened (`task-<change>-<subtask>`) — the orchestrator creates
  them explicitly with `just task-worktree <change> <subtask>` and hands
  the path to the agent, rather than leaving agent isolation to auto-name
  them `agent-<hash>`; a subagent cannot create a named worktree itself,
  and the script refuses any name that is not `task/<change>/<subtask>`,
  so an agent launched with worktree isolation fails at once.
  The recipe runs `scripts/worktree-sibling-create.sh`, the one definition
  of a task worktree; Claude Code's WorktreeCreate hook is a wrapper around
  it, and opencode and Codex call
  `scripts/worktree-sibling-create.sh <branch> [checkout-directory]`
  directly, then works in the path it prints. The script applies the
  subtask-branch rule from "Branches": the branch starts from
  `task/<change>/main` when it exists.
- **Agents commit on their own branch** (see "Commits"). A subtask
  finishes with `just p` green plus a summary; the
  orchestrator reviews each branch and integrates it.
- **Model per subtask: the everyday model by default, the strongest one
  available when the work is genuinely hard** — a subtask spanning several
  subsystems whose pieces are only verifiable together, rather than one
  specified down to the file and line.
