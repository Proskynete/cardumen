## Why

Cardumen creates worktrees in `.claude/worktrees/` (from an OpenSpec change or a PR) and never removes them. `change-worktree-tab` left that out on purpose. Each one keeps its own `target/` or `node_modules/`, and removing them by hand means checking first that nothing is lost.

## What Changes

- Cmd+P lists "Limpiar · <branch>" for each worktree whose PR is merged and that has nothing left to save.
- Choosing it asks for confirmation, showing the ignored files that go with it, and then removes the worktree and its local branch.

## Capabilities

### New Capabilities

### Modified Capabilities
- `change-worktree`: remove a worktree once its PR is merged.

## Impact

`src/worktree.rs` (list candidates, remove), `src/main.rs` (switcher rows and confirmation), README. GitHub only.
