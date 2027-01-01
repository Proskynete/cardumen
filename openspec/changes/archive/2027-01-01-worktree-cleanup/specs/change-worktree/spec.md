## ADDED Requirements

### Requirement: Offer merged worktrees for cleanup
When the quick switcher opens in a GitHub repository with worktrees in `.claude/worktrees/`, the system SHALL look up the merged PRs off the UI thread and list, after every other row, "Limpiar · <branch>" for each of those worktrees that meets all of these: a merged PR from that branch has the worktree's `HEAD` as its last commit, no file is modified or untracked whatever the user's git settings, no file is marked for git to skip its changes, it is not locked, no other worktree is inside it, and no pane or other process is in it. The rows SHALL be filtered by the same fuzzy match. The switcher SHALL NOT wait for the lookup. If the lookup fails, no cleanup row SHALL be shown. Without worktrees there, no `gh` process SHALL start.

#### Scenario: Merged by squash
- **WHEN** the PR of `unread-sessions` was squash-merged, and its worktree is clean and has no tab
- **THEN** Cmd+P shows "Limpiar · unread-sessions"

#### Scenario: Unmerged work
- **WHEN** the worktree `cd-popup` has commits without a merged PR, or modified files
- **THEN** it has no "Limpiar" row

#### Scenario: Commit after the merge
- **WHEN** a worktree has one more commit than its merged PR
- **THEN** it has no "Limpiar" row

#### Scenario: Work git does not report
- **WHEN** a merged worktree has a new file and `status.showUntrackedFiles` is `no`, or a changed file marked `skip-worktree`, or another worktree inside
- **THEN** it has no "Limpiar" row

#### Scenario: Open in a tab
- **WHEN** a pane is inside a merged worktree
- **THEN** it has no "Limpiar" row until that pane closes or leaves

### Requirement: Remove a merged worktree
Choosing "Limpiar · <branch>" SHALL ask for confirmation in the same row, naming the worktree and the branch and listing the ignored files that will be deleted with them. Only a new press of Enter SHALL confirm: a click or a held Enter SHALL NOT. Esc SHALL cancel, and so SHALL any other key. On confirmation the system SHALL check every condition again, remove the worktree without forcing it, and then delete the local branch. If a condition no longer holds, the ignored files are not the ones listed, or git fails, it SHALL stop there and show why. It SHALL never touch the remote branch, the main checkout or a worktree outside `.claude/worktrees/`. While it runs, the row SHALL say "Limpiando…".

#### Scenario: Confirm
- **WHEN** the user picks "Limpiar · unread-sessions" and presses Enter again
- **THEN** the worktree's folder and the local branch `unread-sessions` are gone, and the row disappears

#### Scenario: Ignored files
- **WHEN** the worktree has `target/` and `config.local.json`, both ignored
- **THEN** the confirmation says "También se borran: config.local.json, target/"

#### Scenario: Held Enter
- **WHEN** the user holds Enter on "Limpiar · unread-sessions", or double-clicks it
- **THEN** the row asks for confirmation and nothing is removed

#### Scenario: Cancel
- **WHEN** the user presses Esc at the confirmation
- **THEN** nothing is removed and the switcher shows its list again

#### Scenario: Changed meanwhile
- **WHEN** a file was modified in the worktree after the list was made, and the user confirms
- **THEN** nothing is removed and the row says that it has unsaved changes
