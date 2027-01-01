## Context

Worktrees live in `<repo>/.claude/worktrees/<branch>`. This repository merges only by squash, so a merged branch is not an ancestor of `main` and `git branch --merged` does not see it. `gh pr list --state merged` returns `headRefName` and `headRefOid` for up to 100 PRs in 0.7 s.

`git worktree remove` refuses when there are modified or untracked files, but deletes ignored ones without saying so. That includes `target/`, and also a local settings file with secrets.

## Goals / Non-Goals

**Goals:** remove what is certainly merged, in two keys, without ever losing work.

**Non-Goals:** automatic removal, `--force`, worktrees outside `.claude/worktrees/`, deleting remote branches, unmerged or abandoned worktrees, GitLab (`glab` is not installed on this Mac, so it could not be tested).

## Approaches

1. **Rows in Cmd+P (chosen).** It is where worktrees are opened, and it also covers those without a tab.
2. **A link on the "mergeado" PR card.** Visible at the right moment, but it needs a tab open in the worktree, which must be closed to remove it.
3. **Remove them on their own after the merge.** No keys, but it deletes ignored files nobody was asked about.

## Decisions

- **Merged means: a merged PR from that branch whose last commit is exactly the worktree's `HEAD`.** With a commit made after the merge, the ids differ and it is not offered. A worktree that was just created has no PR, so it is not offered either.
- **Also required:** nothing modified or untracked, not locked, no other worktree inside, and no process inside. A process covers the panes, and also a Claude or a server started from somewhere else.
- **Do not rely on git's own refusal.** Tried with git 2.54: `git worktree remove` deletes without a word new files when `status.showUntrackedFiles` is `no`, changes in files marked `skip-worktree`, and a nested worktree with unsaved work. So the status is asked with explicit options, and the other two are checked apart. With a sparse checkout every left-out file is `skip-worktree`, so those worktrees are never offered.
- **Everything is checked again when confirming**, because the list can be minutes old. If the ignored files are no longer the ones the confirmation named, it stops too.
- **Only Enter confirms, and not a held one.** A click or a key repeat on the row only asks, so a double click or a long press deletes nothing.
- **`git worktree remove` without `--force`, then `git branch -D`.** `-D` is needed because of the squash, and it is safe because the commit is the one GitHub merged.
- **The confirmation lists the ignored files**, as git reports them (a fully ignored folder counts as one): "También se borran: config.local.json, target/". Files go first; past 12 names it says how many more.
- **One `gh` call per opening of Cmd+P, in the background, and only if the repository has worktrees there.** The rows show up when it answers; Cmd+P does not wait.

## Risks / Trade-offs

- [A PR older than the last 100 merged is not found] → its worktree is not offered; nothing is lost.
- [Removing a big `target/` takes seconds] → it runs in a thread, and the row says "Limpiando…".
- [Cmd+P shows 8 rows and these go last] → typing "limpiar" brings these up.
