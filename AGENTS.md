# Agent guide

sandpad runs an application inside a bubblewrap sandbox: separate
namespaces, no network unless asked for, and a private home directory kept
in a box. The workspace holds the `sandpad` launcher (a library and its
binary), `sandpad-askroot` (the root-request helper) and `sandpad-ui` (the
launcher editor).

**Read [ARCHITECTURE.md](./ARCHITECTURE.md) before starting work.** It says
how sandpad works inside — the processes, namespaces, locks and source
layout; [README.md](./README.md) says what the options do; this file only
covers conventions. [PLAN.md](./PLAN.md) is the implementation plan — what
gets built, in what order, what is left — and holds no design; a finished
phase is cut from it. `ARCHITECTURE.md`, `PLAN.md` and `README.md` state
things as they stand and never carry a decision in the spec-driven sense —
no date, no who-decided, no rejected alternatives, no supersession, no
"dropped" or "resolved on" note. That record is the decision log of the
change that settled it, under `openspec/changes/` and its archive; a doc may
link to the change, nothing more.
Behaviour requirements — the behaviour of one part and the behaviour agreed
between parts alike — live in `openspec/specs/`; a requirement may lead the
code, and PLAN.md says what is built. Specs are written for what a change
touches; nothing is back-filled for code that is not changing. Work in
progress is in `openspec/changes/` (see
[agents/task-workflow.md](./agents/task-workflow.md)).

## Stack

Rust, one cargo workspace under `crates/`; C helpers embedded in the
`sandpad` binary and built by its `build.rs`; gpui-kit for `sandpad-ui`.
Linux only: bubblewrap, user namespaces, fuse-overlayfs.

## Agent skills

- Reusable skills live in `.agents/skills/`, which opencode and Codex
  discover directly. A Claude Code entry in `.claude/skills/` is a relative
  symlink to the directory there. Edit the shared target to update every
  agent.
- A skill is loaded by name with the agent's skill tool — in opencode, the
  `skill` tool. The names are the directory names under `.agents/skills/`.
- After installing any new project skill for any agent, inspect it for
  compatibility and synchronize it whenever reusable. Keep one canonical
  copy in `.agents/skills/` with a relative Claude symlink; a copy an
  installer left in `.opencode/skills/` is moved there and gets no link
  back, since opencode reads `.agents/skills/` itself.
  Preview with `python3 scripts/sync-agent-skills.py`, then use `--apply` after
  checking portability. Provider-specific skills stay separate; use
  `--skip <skill>` and document why they cannot be shared.
- OpenSpec artifacts are owned by `openspec update` and are the exception.
  The `openspec-*` skills are real, separate directories in
  `.opencode/skills/`, `.claude/skills/` and `.agents/skills/`; each tool
  gets its own generated command syntax (`/opsx-propose` in opencode,
  `/opsx:propose` in Claude Code). They are never edited by hand and never
  symlinked between agents.
- A review of one agent's work by the other harness runs through the
  `xreview-claudex` skill: Claude Code and Codex take turns appending to the
  change's review log, `review-log.md` beside its `decision-log.md`, which
  holds the findings and the answers and names whose move it is. Each turn
  is a commit on a task branch. Squash the review into one commit before
  integration. The user starts it in Claude Code. Like a decision log the
  review log is append-only and read by entry — `just reviews <change>`
  lists it, `just review <change> <id>...` prints the ones named.

### Rust skills

The Rust conventions that apply only to one kind of work are skills, loaded
when that work starts. **Load the matching skill before writing the code**,
not after a review points at it:

| Skill | Load it before |
|---|---|
| `rust-code-style` | writing or reviewing any Rust in this workspace: layout, constants, comments, signatures, names |
| `rust-errors` | defining an error type, adding a fallible function, wrapping, printing or ignoring an error, ending the process |
| `rust-async-lifecycle` | spawning a task, writing a loop that waits, touching startup or shutdown, handling a signal |
| `rust-testing` | adding or moving a test, or deciding what is worth one |

## Code & architecture

These hold for every line of Rust, with no skill loaded:

- rustfmt + clippy clean; comments only for the non-obvious *why*.
- **Never comment about a removed or redesigned implementation.** When a
  change deletes or avoids something, the comment either goes entirely or
  states the surviving constraint positively — no clause whose referent is
  the removed thing ("without X…", "X would have…"). The rare justified
  case is when a reader of only the current code would *obviously expect*
  the absent thing and needs to know its absence is deliberate. The same
  holds for the docs: no compatibility shims and no legacy notes.
- **Never discard a result with `let _ = …`, in tests either.** Handle it:
  `?`, `match`, `if let Err(error) = …` with a message, or explicit control
  flow; a failure that is the expected case is matched by its kind. Clippy
  enforces it (`let_underscore_must_use`, `let_underscore_untyped`).
- **`thiserror` in libraries, `eyre` in `main`** (`rust-errors`). A
  function that can fail returns a typed error; a variant takes a lower
  error with `#[from]` or, when it carries a fact of its own, is built
  with `map_err`. No `context` method.
- **Nothing outside `main` ends the process**, a forked child before its
  `exec` excepted.
- **Every binary MUST die promptly on SIGINT/SIGTERM, whatever it is
  doing** — needing SIGKILL is a BUG (`rust-async-lifecycle`).
- **`README.md` and `ARCHITECTURE.md` are source code.** A change to an
  option, its behaviour or its output updates the README in the same
  commit; a change to what happens inside updates ARCHITECTURE.md. The
  behaviour requirements live in `openspec/specs/`.
- The decisions behind the code and the docs live in the decision logs of
  the changes that made them.

## Working rules

- **Temporary files and experiments:** prefer a dedicated task subdirectory
  under `workdir/` in the **current worktree**, for example
  `workdir/tmp/<task-name>/`. Keep scratch scripts, logs, captured
  transcripts and throwaway build artifacts together there. When
  worktree-local storage is unsuitable, use a dedicated task subdirectory
  under `~/tmp/`. Never use `/tmp` or scatter temporary files directly in
  either storage root; `/tmp` lives on the size-limited root filesystem.

- **Decision logs are read by entry, never whole.** A change's
  `design.md` is the current state; its `decision-log.md` is append-only
  and mostly history. `just decisions <change>` lists a log's entries with
  their status, `just decision <change> <id>...` prints the ones named.
  This holds in every OpenSpec workflow, including where a skill says to
  read all of a change's artifacts; the whole log is read only when the
  user asks. The rule in full is in
  [agents/task-workflow.md](./agents/task-workflow.md).

## Situational guides

Read the matching guide from `agents/` before working in its area:

- [agents/task-workflow.md](./agents/task-workflow.md) — how work moves
  from an idea to a merged commit: the OpenSpec change (`backlog → in work →
  archive`), the design kind of change and what it may deliver, base vs
  task branches, commits, and a task split across parallel agents in
  worktrees (subtask specs, ownership, waves, what agents may and may not
  do).

## Git & commits

- **A completed task in its own branch and worktree may land on `develop`
  without another approval.** Verify its scope and checks, rebase onto
  current `develop`, squash the unlanded work into one commit, run `just p`
  and fast-forward. Verify integration before removing the completed task's
  worktree and local branch. A completed change merged into `develop` is
  considered archived. A finished subtask leaves its unfinished parent open.
- **Direct commits on `develop`, integration of unfinished work and every
  advance of `main` require explicit user approval.** Stage and propose,
  then wait for the user. Agents commit freely on task branches in their
  worktrees. Keep history linear and never rewrite published history.
  See [agents/task-workflow.md](./agents/task-workflow.md).
- **Work lands on `develop`; nothing is committed on `main`.** `main` only
  moves by fast-forward onto a commit of `develop` the user has signed
  (`just main-ff`); commits on `develop` and on task branches are
  unsigned. Signing is the user's act — never pass `-S`, never work around
  the guard hook (`.githooks/reference-transaction`, enabled once per
  clone with `just git-hooks`).
- **A release is made from `main` only**: the version tag, the crates.io
  publish and the GitHub release all name a commit `main` is on — never
  `develop`, never a task branch.
- Pushes require explicit approval. Never force-push or use `--no-verify`.
  Nothing is tagged, published to crates.io or released without the user.
- Never add AI co-authoring (no `Co-Authored-By: Claude ...` trailers, no AI
  attribution anywhere in the message).
- Don't wrap commit messages in `"$(cat <<'EOF' ... EOF)"` subshell heredocs.
  Use plain `-m "subject" -m "body"` (or `-F` from a file). The heredoc form
  is only justified when shell variable interpolation is actually required.
- Use `just` for linting and compilation checking. Before committing, run
  `just p` (alias for `just prepare`) — it chains `cargo check` + `cargo
  clippy -D warnings` + `cargo fmt --check` + `cargo machete` + `cargo test`
  + `spec-check` (the project OpenSpec schema, then `openspec validate
  --strict` over the specs and every specified OpenSpec change, each of
  which must carry its decision log).
