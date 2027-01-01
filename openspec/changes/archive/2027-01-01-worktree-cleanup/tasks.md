## 1. Git

- [x] 1.1 `worktree::list(repo)`: those under `.claude/worktrees/`, from `git worktree list --porcelain` (path, `HEAD`, branch, locked)
- [x] 1.2 `worktree::removable(…)`: clean, not locked, and `HEAD` equal to the merged PR's commit; `ignored(dir)` for the confirmation
- [x] 1.3 `worktree::remove(…)`: check again, `git worktree remove`, `git branch -D`
- [x] 1.4 Tests with a temporary repository: merged and clean, modified, untracked, a later commit, locked, a path outside the folder

## 2. Switcher

- [x] 2.1 Look up the merged PRs in a thread when it opens, only if there are worktrees; leave out those with a pane inside
- [x] 2.2 "Limpiar · <branch>" rows at the end, with confirmation, "Limpiando…" and errors

## 3. Verify

- [ ] 3.1 `cargo test`, `cargo clippy`; by hand in a test repository, not this one: remove a merged worktree and check that one with changes is not offered
- [x] 3.2 README
