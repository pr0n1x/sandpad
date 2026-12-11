# Git plumbing the task workflow relies on (agents/task-workflow.md).

# The link lands in git's own hooks folder, which every worktree of the
# clone shares, and points at the main checkout's copy. A hook already
# there is left alone: the recipe fails.
# Once per clone: link the tracked main-guard hook into .git/hooks.
git-hooks:
    ln -s ../../.githooks/reference-transaction "$(git -C '{{justfile_directory()}}' rev-parse --path-format=absolute --git-common-dir)/hooks/reference-transaction"

# scripts/worktree-sibling-create.sh is the one definition of a task
# worktree, so a worktree made by hand goes through it like the agents' do.
# Create the worktree for task/<change>/<subtask> in the sibling worktrees folder.
task-worktree change subtask:
    '{{justfile_directory()}}/scripts/worktree-sibling-create.sh' 'task/{{change}}/{{subtask}}' "$PWD"

# main only moves onto a commit the user has signed. The guard hook
# (.githooks/reference-transaction) refuses an unsigned tip anyway, but
# only after git has already touched the working tree — so the tip of
# develop is checked first.
# Fast-forward main onto the signed tip of develop.
main-ff:
    #!/usr/bin/env bash
    set -euo pipefail
    cd '{{justfile_directory()}}'
    if ! git verify-commit develop 2>/dev/null; then
        echo "develop's tip $(git rev-parse --short develop) is not signed — sign it, then run this again." >&2
        exit 1
    fi
    if [ "$(git branch --show-current)" = main ]; then
        git merge --ff-only develop
    else
        git fetch . develop:main
    fi
