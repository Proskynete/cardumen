# change-worktree Specification

## Purpose
Start or resume an OpenSpec change from the quick switcher, each in its own git worktree and tab.
## Requirements
### Requirement: Changes in the quick switcher
The quick switcher SHALL list, after the tabs, each active OpenSpec change of the focused pane's repository (folders in `openspec/changes/` other than `archive`) as "Nuevo · <change>", filtered by the same fuzzy match. A change whose worktree is already open in a tab SHALL not get a "Nuevo" row; its tab is listed instead.

#### Scenario: Unstarted change
- **WHEN** the repo has changes `pr-ci-status` and `perf-budget` and no tab is in their worktrees
- **THEN** Cmd+P shows "Nuevo · pr-ci-status" and "Nuevo · perf-budget"

#### Scenario: Already open
- **WHEN** a tab's pane is in `.claude/worktrees/pr-ci-status`
- **THEN** Cmd+P shows that tab and no "Nuevo · pr-ci-status" row

### Requirement: Start a change in its worktree
Choosing "Nuevo · <change>" SHALL ensure a git worktree at `<repo>/.claude/worktrees/<change>` on branch `<change>`: reuse the worktree if it exists, check out the branch if it exists, else create the branch from the main checkout's `HEAD`. Then it SHALL open a tab in that directory named `<change>` and, once the shell is ready, run `claude`. If `.claude/worktrees/` is not ignored, the system SHALL add it to `.git/info/exclude`. If the change folder is not in the new worktree (not committed yet), the system SHALL copy it there from the main checkout, leaving the original. If git fails, no tab SHALL open and the row SHALL show git's error.

#### Scenario: First start
- **WHEN** the user picks "Nuevo · pr-ci-status" and neither the branch nor the worktree exists
- **THEN** branch `pr-ci-status` is created from `HEAD`, the worktree is added, and a tab named "pr-ci-status" opens there running `claude`

#### Scenario: Branch exists
- **WHEN** branch `pr-ci-status` exists but has no worktree
- **THEN** the worktree checks out that branch; no new branch is created

#### Scenario: Not ignored
- **WHEN** the repo does not ignore `.claude/worktrees/`
- **THEN** `/.claude/worktrees/` is appended to `.git/info/exclude` and `git status` in the main checkout does not list the worktree

#### Scenario: Proposal not committed
- **WHEN** `openspec/changes/pr-ci-status/` exists only as untracked files in the main checkout
- **THEN** the worktree gets a copy of that folder and the main checkout keeps its own

#### Scenario: Git fails
- **WHEN** the branch is already checked out in another worktree
- **THEN** no tab opens and the row shows git's error line

### Requirement: Offer merged worktrees for cleanup
When the quick switcher opens in a GitHub or GitLab repository with worktrees in `.claude/worktrees/`, the system SHALL look up the merged PRs/MRs off the UI thread and list, after every other row, "Limpiar · <branch>" for each of those worktrees that meets all of these: a merged PR/MR from that branch has the worktree's `HEAD` as its last commit, no file is modified or untracked whatever the user's git settings, no file is marked for git to skip its changes, it is not locked, no other worktree is inside it, and no pane or other process is in it. The rows SHALL be filtered by the same fuzzy match. The switcher SHALL NOT wait for the lookup. If the lookup fails, no cleanup row SHALL be shown. Without worktrees there, no `gh` or `glab` process SHALL start.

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

