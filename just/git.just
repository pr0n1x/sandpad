# Git plumbing the task workflow relies on (agents/task-workflow.md).

# scripts/worktree-sibling-create.sh is the one definition of a task
# worktree, so a worktree made by hand goes through it like the agents' do.
# Create the worktree for task/<change>/<subtask> in the sibling worktrees folder.
task-worktree change subtask:
    '{{justfile_directory()}}/scripts/worktree-sibling-create.sh' 'task/{{change}}/{{subtask}}' "$PWD"
