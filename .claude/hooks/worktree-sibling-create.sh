#!/usr/bin/env bash
# WorktreeCreate hook: translate Claude Code's hook JSON (stdin) into the
# shared script's arguments and print the worktree path it returns.
# Docs show two input shapes: {name} (worktrees.md) and {worktree_path, branch}
# (hooks.md); an explicit branch wins over the worktree name.
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
input=$(cat)
cwd=$(jq -r '.cwd // empty' <<<"$input")
name=$(jq -r '.name // empty' <<<"$input")
if [ -z "$name" ]; then
    wtpath=$(jq -r '.worktree_path // empty' <<<"$input")
    name="${wtpath##*/}"
fi
branch=$(jq -r '.branch // empty' <<<"$input")
[ -n "$branch" ] || branch="$name"
if [ -z "$branch" ]; then
    echo "WorktreeCreate hook: no worktree name or branch in hook input" >&2
    exit 1
fi
exec "$script_dir/../../scripts/worktree-sibling-create.sh" "$branch" "${cwd:-$PWD}"
