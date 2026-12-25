---
name: xreview-claudex
description: Review of one agent's work by the other harness (Claude Code and Codex), run as an autonomous loop of review, fix and re-review through one committed, append-only review log, every turn its own commit. Use when the user asks for a Codex review of Claude's work or a Claude review of Codex's work, asks to continue or re-check such a review, or when a queued message or a change's `review-log.md` says it is your turn.
---

# xreview-claudex

Two agents in two harnesses take turns on one log. The log is the whole
state of the review: who moves next, what was found, what was answered.
Messages between the harnesses carry no content — they only say "your
turn, read the log".

## The review log

`review-log.md` in the folder of the change under review, beside its
`decision-log.md`: `openspec/changes/<change>/` while the change is in
work, `openspec/changes/archive/<date>-<change>/` once it is archived. A
review of an archived change appends to the log in the archive; the change
folder is never recreated for it. A later review of the same change
continues the same log.

The log is committed. **Every turn ends in a commit**, so the history of
the branch reads work → review → fix → review, and the log at any commit
says what was known then.

It is written like a decision log: **append-only and chronological**, one
entry per thing said, numbered `R1`, `R2`, … through the life of the file.
An entry is never edited and never removed; a change of mind is a new
entry that names the one it supersedes. The single field that changes
after an entry is written is a finding's `Status`.

The file opens with:

```markdown
# Review log

Append-only and chronological. One entry per finding, answer or handover,
numbered within the file; an entry is never edited — a finding that
changes is a new entry that names the one it supersedes.
```

Every heading is `## R<n> (YYYY-MM-DD) — <the entry as a statement>`. There
are five kinds of entry.

**start** — opens a review and fixes its parties.

```markdown
## R1 (2026-12-09) — Codex reviews task/add-stand

- **Kind:** start
- **By:** claude
- **Author:** claude
- **Reviewer:** codex
- **Codex-Thread:** <uuid or exact session name>
- **Branch:** task/add-stand/review
- **Scope:** <head sha> against <base branch> (<base sha>)
- **Next:** reviewer
```

**finding** — one defect, by the reviewer. It has `Status` in place of
`Kind`.

```markdown
## R2 (2026-12-09) — Failed monitor setup leaks two connections

- **Status:** open <!-- or: closed by R<n> | superseded by R<n> -->
- **By:** codex
- **Severity:** P2
- **Where:** `stand/driver/src/redis.ts:100`
- **Finding:** <what is wrong and what it causes>
- **Evidence:** <reproduced: how | read from the code>
- **Follows:** R<n> <!-- only when it supersedes an earlier finding -->
```

**fix** and **dispute** — the author's answer to one finding.

```markdown
## R5 (2026-12-09) — Both connections are registered before monitor starts

- **Kind:** fix <!-- or: dispute -->
- **By:** claude
- **Answers:** R2
- **Commit:** <sha> <!-- absent in a dispute -->
- **Answer:** <what changed, or why the code stands as it is>
```

**turn** — the last entry of every turn: what the turn covered and who
moves next.

```markdown
## R8 (2026-12-09) — Round 1 reviewed: three findings

- **Kind:** turn
- **By:** codex
- **Round:** 1
- **Scope:** <head sha> against <base branch> (<base sha>)
- **Verification:** <what was run and its result; what was not run>
- **Next:** author <!-- or: reviewer | nobody (clean) | user: <the question> -->
```

- **The last `Next` in the file names whose move it is**, and only that
  agent appends. `nobody (clean)` and `user: …` end the loop.
- `Scope` is always commits: the review reads what is committed, never
  the working tree.
- The date is today's (`date +%F`).

**Read the log by entry, never whole.** `just reviews <change>` lists
every entry with its status or kind and ends with the current `Next`;
`just review <change> R<n>...` prints the ones named. A turn opens the findings still `open`,
the answers to them and the last `turn` entry.

## Starting

The loop starts in Claude Code, which is the side that can wait for the
other. The user names the change, the direction and, the first time for a
change, the Codex session — a UUID or the exact name of a running session;
later reviews take it from the last `start` entry.

Both agents commit, so the loop runs on a branch where an agent commits
without asking, and both work in the one worktree that has it checked out:

- **On a task branch** — the loop runs there.
- **On a base branch** — the loop gets a fix branch,
  `task/<change>/review`, in its own worktree (`just task-worktree <change>
  review`), started from the tip that holds the work. Nothing the loop
  writes lands on the base branch; integrating the fix branch afterwards
  follows the task-workflow approval rules and lands squashed (see
  "Landing on a base branch").

The work under review is committed before the loop starts. Uncommitted
work on a base branch is the user's commit to make: ask.

- **Codex reviews Claude's work.** Claude appends the `start` entry with
  `Next: reviewer`, commits it and hands over.
- **Claude reviews Codex's work.** Claude appends the `start` entry, takes
  the reviewer's turn at once, commits and hands over.

A log whose last `Next` is `author` or `reviewer` holds an unfinished
review: continue it. Otherwise a new review is a new `start` entry.

Codex, asked by the user directly, takes the turn the log gives it; with
no review open it appends the `start` entry and its review as the reviewer
and tells the user to start the loop in Claude Code. Its own session is
`$CODEX_THREAD_ID`.

## The reviewer's turn

1. Read the diff of `Scope` and what the change claims to do — its
   OpenSpec change (under `openspec/changes/` or its archive) when there is
   one. On a later round, re-read the head: the author has moved it.
2. Judge each answer against the code:
   - a fix that removes the finding, or a dispute whose reason you accept —
     set the finding's `Status` to `closed by R<the answer>`;
   - a fix that leaves something, or a dispute you do not accept — append
     a new finding that states what remains, with `Follows: R<the
     finding>`, and set the old one to `superseded by R<the new one>`.
3. Append a finding for each new defect, regressions from the fixes
   included. Reproduce where that is cheap; `Evidence` says which it was.
4. Append the `turn` entry. `Next` is `nobody (clean)` with no finding
   open; `user: <the question>` when a finding follows a dispute or
   supersedes one that already superseded another; otherwise `author`.
5. Commit the log alone: `Review <change>, round <n>`.

**The reviewer changes no file but the log**, and its commit holds nothing
else. A fix it can see is written into the finding.

## The author's turn

1. For each `open` finding: fix it or dispute it. A fix is the smallest
   change that removes the finding, with the test that would have caught
   it where the project's testing rules call for one.
2. Run the project's checks (`just p`).
3. Commit the fixes, one commit per finding where they separate cleanly,
   each with a subject that says what the commit does.
4. Append one `fix` or `dispute` entry per finding, the fix naming its
   commit. The author never touches a finding's `Status`.
5. Append the `turn` entry with `Next: reviewer`, its `Scope` at the last
   fix commit.
6. Commit the log alone: `Answer the review of <change>, round <n>`.

A finding that needs a decision the user has not made — a change of
behaviour, scope or design — is not the author's to settle: the `turn`
entry carries `Next: user: <the question>`.

## Handing over

After the turn's commit, with the working tree clean:

**In Claude Code.** Tell Codex, then wait for the log.

```bash
codex queue --thread "<Codex-Thread>" --resume \
  --message "xreview-claudex: your turn on <change>. Load the xreview-claudex skill and work in <absolute path of the worktree>"
```

Wait in the background (the Monitor tool, or a background command) until
the last `Next` is no longer the one you wrote, then take the turn it
names:

```bash
f=$(just _change-log <change> review-log.md)
mine=$(grep '^- \*\*Next:\*\*' "$f" | wc -l)
while [ "$(grep '^- \*\*Next:\*\*' "$f" | wc -l)" -eq "$mine" ]; do sleep 10; done
grep '^- \*\*Next:\*\*' "$f" | tail -1
```

Do not end the turn while the loop is open: the wait is what brings you
back. When `Next` is `nobody (clean)` or `user: …`, stop and report to the
user: the rounds, what was fixed, each finding left open with the answer
it got, by entry id, and the branch that holds the commits.

**In Codex.** End the turn with one line quoting the `Next` you wrote.
Claude is watching the log; nothing is sent.

## Landing on a base branch

The loop's commits — the start, every review, every fix, every answer —
are its working record, and **they are squashed into one commit before
they land on a base branch**. A base branch gets one commit per review;
the turn-by-turn history stays in the review log that commit holds.

Landing follows [task-workflow](../../../agents/task-workflow.md): a clean,
completed task or review-fix branch may land squashed on `develop` without
another approval. Unfinished work and every advance of `main` still require
approval. Releases follow Sandpad's signed `just main-ff` workflow.
Once the last `Next` is `nobody (clean)`, the task's required checks pass, and
landing is authorized under those rules:

1. In the clean worktree, rebase the unlanded work onto current `develop`.
   Recheck any conflict resolutions before closing the review. Squash
   the review commits into one, starting with the `start` entry's commit.
   Preserve preceding task work when the review ran on its branch.
2. The subject says whose review it was and what came of it —
   `Review <change> with Codex: three findings fixed`, `… : no
   findings` — and the body says in a sentence each what was fixed.
3. Check that the squash preserved the reviewed, rebased tree and run
   `just p` on the final result.
4. Fast-forward `develop` to it (`git merge --ff-only`). Reviews
   that stacked on one another land in the order they ran, each squashed
   on the one before.

A `Commit` field in the log names a commit of the loop's branch, which the
squash drops from the base branch's history; what the fix did is in the
entry's own text. A review that ends with `Next: user: …` is not landed
until the question is settled and the loop closed.

## Limits

- The loop runs until no finding is open or the user's decision is
  needed; there is no round limit.
- Two attempts per finding. A finding that supersedes one which itself
  superseded another goes to the user.
- One exchange per dispute. The reviewer either accepts the author's
  reason or the finding goes to the user; nobody argues a second time.
- Neither agent widens the scope: the reviewer reviews `Scope`, the author
  fixes findings.
- Nothing is pushed, and nothing is committed on a base branch. What
  lands there afterwards is the one squashed commit.
