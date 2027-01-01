# pr-dashboard Specification

## Purpose
A full-window dashboard of open pull requests and merge requests across all the user's repos on GitHub and GitLab, with a preview and read-only actions, so reviewing what is pending does not need a browser.
## Requirements
### Requirement: Open and close
Cmd+E and the panel's "Ver los N abiertos" link SHALL open the dashboard over the pane area. Cmd+E, Esc and the "esc" button SHALL close it. While it is open, the panes are hidden (the tab bar stays), and keystrokes other than the dashboard's own keys, Esc and Cmd shortcuts SHALL NOT reach any shell.

#### Scenario: Open from the panel
- **WHEN** the panel shows "Ver los 7 abiertos" and the user clicks it
- **THEN** the dashboard opens on the "Este repo" section

#### Scenario: Esc
- **WHEN** the dashboard is open and the user presses Esc
- **THEN** the terminal returns, with the same tab and pane focused

### Requirement: Sections
The dashboard SHALL have three sections, shown as tabs with their counts:
- "Míos": open PRs/MRs authored by the logged-in user.
- "Por revisar": open PRs/MRs where the logged-in user's review is requested.
- "Este repo": open PRs/MRs of the focused pane's repository.

"Míos" and "Por revisar" SHALL cover every repository the user can see on github.com through `gh` and on one GitLab host through `glab`: the host of the focused pane's GitLab repository, else gitlab.com. Archived repositories SHALL be excluded. Each section SHALL show at most 30 rows per provider. Tab and Shift+Tab, or a click on a tab, SHALL switch sections. Cmd+E SHALL open on "Míos". The panel link SHALL open on "Este repo".

#### Scenario: Both hosts
- **WHEN** the user authored GitHub PR #103 in `Proskynete/blog-content-manager` and GitLab MR !41 in `cmpc/qa-findings`
- **THEN** "Míos" lists both rows, newest update first

#### Scenario: Not in a repo
- **WHEN** the focused pane is not in a git repository with a GitHub or GitLab remote
- **THEN** "Este repo" shows "Fuera de un repo con GitHub/GitLab"

### Requirement: Rows
Each row SHALL show: the provider mark ("GH" or "GL"), the repository path, the number ("#103" or "!41"), the title, the author, the CI state ("✓", "✗", "●" or nothing, as in session-context), the review state (draft, abierto, aprobado or cambios pedidos), the lines added and removed, and the update time as relative Spanish text ("hace 3 h", "hace 2 d", "hace 2 años"). Text that does not fit SHALL be cut with "…".

#### Scenario: Draft with failing CI
- **WHEN** a PR is a draft and its last commit's checks have one failure
- **THEN** its row shows "draft" and "✗"

### Requirement: Preview
The selected row's details SHALL show on the right: title, the description as Markdown, the list of checks with their state, the reviewers with their review state, and the comment count. Details SHALL be fetched when a row is selected and cached for the open dashboard. While loading, the preview SHALL say "Cargando…". On failure, it SHALL show the CLI's error line.

#### Scenario: Select a row
- **WHEN** the user moves the selection to MR !41
- **THEN** the preview shows "Cargando…" and then !41's description, pipeline jobs and reviewers

### Requirement: Navigation and actions
Up/Down or j/k SHALL move the selection. A click on a row SHALL select it and open its PR/MR in the browser, and the pointer SHALL be a hand over rows. Enter or "o" SHALL open the selected PR/MR in the browser. "y" SHALL copy its URL to the clipboard. "c" SHALL open its source branch in a worktree tab: fetch the branch from the remote, then reuse or create the worktree as in change-worktree, and open a tab there. This needs a pane open in a clone of the PR's repository. Otherwise, and for PRs from forks, "c" SHALL show why it is not available and do nothing. The dashboard SHALL NOT approve, merge, comment on or change any PR/MR.

#### Scenario: Check out
- **WHEN** a pane is open in a clone of `Proskynete/cardumen` and the user presses "c" on #28 (branch `fix/glab-error-banner`)
- **THEN** the branch is fetched, a worktree is created at `.claude/worktrees/fix/glab-error-banner`, and a tab named "fix/glab-error-banner" opens there

#### Scenario: Repo not open
- **WHEN** no pane is in a clone of the PR's repository and the user presses "c"
- **THEN** a notice says "Abre un panel en <repo> para hacer checkout" and nothing else happens

#### Scenario: Click a row
- **WHEN** the user clicks the row of #172
- **THEN** #172 is selected, its preview shows, and its page opens in the browser

#### Scenario: Copy URL
- **WHEN** the user presses "y" on #103
- **THEN** the clipboard holds `https://github.com/Proskynete/blog-content-manager/pull/103`

### Requirement: Fetching and errors
Lists SHALL be fetched off the UI thread when the dashboard opens, reused if they are less than 2 minutes old, and refreshed with "r". Each provider SHALL use one query per refresh for its sections. When a provider's CLI is missing, not logged in or fails, its rows SHALL be replaced by one line with the reason, and the other provider SHALL still show. No process SHALL start while the dashboard is closed.

#### Scenario: glab not logged in
- **WHEN** `glab` has no token and `gh` works
- **THEN** "Míos" lists the GitHub PRs and one line "GitLab: glab no tiene sesión (glab auth login)"

#### Scenario: Closed dashboard
- **WHEN** the dashboard has never been opened
- **THEN** no `gh api graphql` or `glab api graphql` process runs

### Requirement: Date range
The dashboard SHALL filter every section by the last update of the PR/MR, with the presets "7 días", "30 días", "90 días", "1 año" and "Todo" (no filter, the default). The presets SHALL show as clickable chips above the rows, with the active one highlighted, and "f" SHALL move to the next preset. The filter SHALL be applied by the GitHub and GitLab queries (update date on or after today minus the preset), so the 30-row limit counts only matching PRs/MRs. Changing the preset SHALL refetch. The chosen preset SHALL stay while Cardumen runs, also across closing and reopening the dashboard. Cached lists SHALL be reused only for the same preset.

#### Scenario: Last month
- **WHEN** the user clicks "30 días" on 2026-12-15
- **THEN** both providers are queried for PRs/MRs updated on or after 2026-11-15, and "Por revisar" no longer lists a PR last updated 8 years ago

#### Scenario: Reopen
- **WHEN** the user chose "7 días", closed the dashboard and opens it again
- **THEN** "7 días" is still active

