#!/usr/bin/env bash
# The one definition of a task worktree — where it lives, and its branch. The Claude Code hook (.claude/hooks), Codex and
# `just task-worktree` all go through it. Creates the worktree in the
# sibling "<repo>-worktrees/<branch-with-dashes>" folder; stdout is only its
# absolute path, everything else goes to stderr.
# Usage: worktree-sibling-create.sh <branch> [checkout-directory]
set -euo pipefail

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ] || [ -z "$1" ]; then
    echo "Usage: $0 <branch> [checkout-directory]" >&2
    exit 1
fi
branch="$1"
[ -z "${2:-}" ] || cd "$2"
git check-ref-format --branch "$branch" >&2

# A task worktree is named after its change (agents/task-workflow.md,
# "Branches"). A name an agent harness made up — Claude Code's agent
# isolation asks for agent-<hash> — is refused here, so the orchestrator
# creates the worktree itself and hands the agent its path.
if ! [[ "$branch" =~ ^task/[^/]+/[^/]+$ ]]; then
    echo "worktree-sibling-create: '$branch' is not task/<change>/<subtask>." >&2
    echo "Create the worktree with: just task-worktree <change> <subtask> (task/<change>/main for a change done by one agent), then work in the path it prints; do not use agent worktree isolation." >&2
    exit 1
fi
worktree_name="${branch//\//-}"

# The main checkout's root, also when the hook runs inside a worktree: the
# worktrees folder is one, shared, next to the main checkout.
repo_root=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")
dir="$(dirname "$repo_root")/$(basename "$repo_root")-worktrees/$worktree_name"
mkdir -p "$(dirname "$dir")"

# A new branch starts at the current commit — except a subtask of a task
# that has its own branch (task/<change>/main), which starts from that
# branch wherever the hook runs.
start_point=HEAD
if [[ "$branch" =~ ^(task/[^/]+)/[^/]+$ ]]; then
    task_main="${BASH_REMATCH[1]}/main"
    if [ "$branch" != "$task_main" ] && git show-ref --verify --quiet "refs/heads/$task_main"; then
        start_point="$task_main"
    fi
fi

if git show-ref --verify --quiet "refs/heads/$branch"; then
    git worktree add "$dir" "$branch" >&2
else
    git worktree add -b "$branch" "$dir" "$start_point" >&2
fi

echo "$dir"
